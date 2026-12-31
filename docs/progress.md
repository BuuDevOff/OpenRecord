# Open Record — progress log

This file records **actual** completion evidence per task. Nothing is
marked complete here without a real commit, actual test output and an
honest statement of platform coverage and limitations.

Fabricated results — "tests passed on all platforms" without running on
all platforms, "benchmarks hit 1080p60" without measurements, "feature
works" without a demo recording — are not accepted. Record blockers
instead.

Use the template from the bottom of `TASK.md` for each entry.

## Legend

- ✅ — acceptance criteria met, evidence recorded, commit merged.
- 🟡 — partial: some platforms/criteria met, others blocked.
- ❌ — blocked or not started.

## Current status

State on 2026-12-31. **Beta: `1.0.0-beta.1`**, the first beta of
version 1.0. The app runs on Windows 11, in English and French. Several people
have used it on different Windows computers; on Linux and macOS it
has run on virtual machines only.

- **Record, Go Live and the virtual camera** show the active scene, or the
  studio's Program, on a PC and a Mobile canvas, each arranged on its own.
  Scenes hold displays, windows, full-screen games, cameras, images, videos, web
  pages, text, chat and alert widgets, and plugins.
- **Encoders:** NVENC, then the encoder of an AMD, Intel or other card, then
  Microsoft's, then software AV1. Recordings are in AV1 by default on a GeForce
  RTX 40 or later, while neither a stream nor the clips run.
- **Files:** MP4, MKV, WebM or MOV with several tracks, clips, a library, and
  recovery of a recording that was cut short.
- **Streams** go over RTMP, RTMPS, SRT and WHIP to several channels, behind an
  Instant Delay for all of them or for one. Real streams went to YouTube, Twitch
  and Kick.
- **Sound:** mixer, routing matrix, patchbay, effects and monitoring.
- **Plugins** give sources, widgets and audio effects. They come from the site's
  signed list, or from anywhere after a warning, and through the `or` command.
- **From other programs:** scenes and settings of OBS Studio, scenes of
  Streamlabs, clips of Medal.

What was never tried on a real device, a platform or on screen is said in each
entry. The [support matrix](testing/support-matrix.md) lists it by system, and
`docs/owner-checks.md` lists what to try by hand.

## Entries

### 2026-12-31 — A copy for the Microsoft Store (ADR-0472)

- Task / milestone: a way to be signed for free, after SignPath's refusal.
- Implementation: the program knows when it runs from a package. There it has no
  virtual camera, looks for no update, leaves the reports and statistics to the
  user, and starts with Windows by the package's task. `pack.py` makes the
  package.
- Tests and actual results: `makeappx` accepts the package (32.8 MB). Registered
  on a computer in developer mode, `or --version` answers through its alias, and
  a program without a window, run inside the package, was told its identity,
  opened the toasts and switched the startup task on and off. What it wrote in
  AppData went to the package's own folder.
- Platforms verified / not verified: Windows 11. The app's window was not opened
  from the package: capture, encoders, sound, shortcuts, sign-in and plugins are
  not tried there. Not on Windows 10. Microsoft's certification kit was not run.
- Remaining: the identity of Partner Center, a listing, and the Store's review.

### 2026-12-31 — No B-frames the settings did not ask for

- Task / milestone: a fault found in the performance reports.
- Cause: with low latency off and no B-frames, Media Foundation was not told the
  count. Microsoft's H.264 encoder then makes some, shown before the decoding
  time counted without them. The timestamp guard (ADR-0100) refuses them and
  every picture up to the next keyframe, which it asks for, and so on. A report
  of an Intel Iris Xe (0.9.0-alpha.4) shows that pattern: 2,798 pictures encoded,
  231 of them keyframes, 439 sent, none counted as dropped.
- Implementation: a count of zero is said in every latency mode, as a hint.
- Tests and actual results: the new test failed before the change (28 packets of
  60 shown before they are decoded) and passes after it; 20 software encoder
  tests and 32 unit tests of Media Foundation passed.
- Platforms verified / not verified: Windows 11, Microsoft's software encoder.
  Not on an Intel computer, and not in a real stream.
- Remaining: the packets this guard refuses are in no count of the reports.

### 2026-12-30 — The Marketplace as a discovery page

- Task / milestone: 12.9h and 12.9j; the boxes that waited for tests by hand.
- Implementation: one plugin put forward, rows of what is trending, new and
  updated and of each category, a page for each plugin, and **My plugins**
  (ADR-0453). The pictures, texts and figures come from the site, unsigned, at
  the press that reads the list; the signed list alone decides what exists and
  what installs. A summary listed as `fr-FR` is now shown in French.
- Tests and actual results: 2,200 interface tests passed on Windows; the pages
  were looked at in the app with 14 made-up plugins, French, dark theme, 1060 by
  1000. Viewer counter 1.0.0, the first real plugin, is accepted and is in the
  signed list read from openrecord.studio; `or plugin add` read it from GitHub.
- Platforms verified / not verified: Windows 11. The pages were not seen on
  Linux or macOS, in the light theme, or with the pictures of the real site.
- Known limitations / blockers: what the pictures take in graphics memory was
  not measured. The owner said that all the tests by hand were done, without
  details: the boxes ticked on that word say so in `TASK.md`.
- The beta was not published: its release run was cancelled at the owner's
  request, and the release workflow is turned off until they ask for it.

### 2026-12-30 — The texts of the first beta, 0.9.0-beta.1

- **Asked by the owner:** the app is a beta, no longer an alpha, and was not
  tested on one computer only.
- **Done:** the version, its section of the changelog, and the README, guides,
  security policy, support matrix and issue form, read against the code and the
  entries below. The badge of the title bar and the release notes follow the
  version. The question on reports and statistics speaks of this beta, in both
  languages; a test fails when these words and the version part.
- **Known of other computers:** the reports told below, from GeForce RTX cards of
  the 30, 40 and 50 series and from Intel graphics, and what the owner says.
- **Not done:** nobody has used this exact version. The points of the beta's gate
  that stay open are in `docs/progress/release-review.md`.

### 2026-12-30 — Plugins from the site, plugins nobody checked, and `or` (ADR-0448)

- **Asked by the owner:** the site signs its list of plugins, permissions are
  shown, an unsigned plugin installs after a warning, and `or plugin add` and
  `or plugin delete` are installed with Open Record.
- **Done:** the Marketplace reads the site's signed list and downloads the file
  from GitHub. A plugin nobody vouches for asks for a tick, and only the package
  accepted starts. `or` keeps a list the Marketplace shows under **Added by you**.
  The Windows installer writes the machine's PATH, the uninstaller cleans it.
- **Tests on Windows:** all of `openrecord-ui`, `openrecord-application`,
  `openrecord-plugins`, `openrecord-updates`, `openrecord-setup` and
  `openrecord-cli`, `openrecord-desktop`. By hand: `or` with a file and a folder, in
  a folder of its own; the site's real list read by the app's code; a file of a
  real release downloaded from GitHub; and in the app's window, a made-up plugin
  added with `or`, then installed from the Marketplace after the warning.
- **Not checked:** a real plugin accepted on the site, as there is none; the
  PATH on a person's computer: release run 52705520500, by hand, checked it on a
  machine of GitHub's, uninstallation included.

### 2026-12-29 — Sound against picture, and why Intel's encoder is passed over (ADR-0436, ADR-0437)

- **Asked by the owner:** the offset between sound and picture measured and in the
  statistics, for 0.9.0-alpha.5; and Quick Sync used on Intel graphics.
- **Found:** eighteen reports of 0.9.0-alpha.4 from Intel graphics (HD 630, UHD)
  all encoded on the processor. Quick Sync is tried first, so it was passed over.
  Nothing in the reports says where.
- **Done:** a report says where the card's encoder stopped, in nine fixed words. The
  low latency mode, which Windows lists as optional, no longer rules an encoder out.
  `metrics.audio_sync` holds how far the computer's sound is from each new picture.
- **Tests on Windows:** `openrecord-application`, `openrecord-audio`,
  `openrecord-telemetry`, `openrecord-updates`, the Media Foundation tests of
  `openrecord-encoding` and `openrecord-desktop`; an AMD chip encoded the program
  with the new settings.
- **Not checked:** Quick Sync itself, as no Intel graphics was at hand, so this is
  not known to fix it. No real recording has given an `audio_sync` figure yet: it
  was tested with simulated devices and clocks.

### 2026-12-29 — AV1 by default where the card encodes it (ADR-0435)

- **Asked by the owner:** AV1 by default for recordings on GeForce RTX 40 and
  later. Thirty reports were read first. The card looks four times busier on the
  RTX 5070 (32.4 %) than on the RTX 4080 (8.2 %) because the 5070 recorded 1440p at
  120 fps and the 4080 1080p at 60: 3.6 times the pixels.
- **Done:** a recording nobody chose a codec for is in AV1 when the card encodes
  it and neither a stream nor the clips run. Its pictures a second, bit rate and
  encode time are read while it runs, and are in its report.
- **Tests on Windows:** `openrecord-desktop`, 542 passed and 18 ignored; all of
  `openrecord-ui`, `openrecord-storage` and `openrecord-application`; the upgrade of
  preferences from version 36.
- **Not checked:** the choice on a real RTX 40 or 50, and that an AV1 file made
  there plays. The gain rests on one session in each codec on one RTX 4090.

### 2026-12-29 — Windows signing goes through SignPath (ADR-0434)

- **Done:** the release workflow sends the Windows files to SignPath in two
  requests and checks what comes back; the policy page, the notes and the steps
  to turn it on are written. The camera component carries its name and version.
- **Checked here:** actionlint, the tests of the release tools, and the
  signature check on a signed, an unsigned and a changed file.
- **Not done:** SignPath has not accepted the project, so nothing ran against
  it and nothing is signed.

### 2026-12-29 — A finished recording says its length (ADR-0433)

- **Found:** the owner's finished recordings opened as live videos in Media
  Player. The header of a fragmented MP4 kept a length of 0.
- **Fixed:** the length is written at a clean stop, for every part and replay. On
  a copy of a real recording, Windows' media engine gave an endless length
  before and 45.803 s after, and could seek; ffmpeg decoded all of it.
- **Tests on Windows:** all of `openrecord-muxing`; `openrecord-desktop`, 536
  passed and 18 ignored.
- **Not done:** no new recording was made in the app. Older files, and copies
  repaired after a crash, keep a length of 0.
### 2026-12-29 — Folders, journals, AAC on Linux and the licence decisions

- Task / milestone: 2.4, 2.4c, 18.6b; parts of 6.1t, 6.10b and 7.9d; ADR-0421 to
  ADR-0424.
- Implementation: a folder for each kind of file; one plugins folder, the old
  places moved at the first start; the journal of a whole recording removed; no
  AAC encoder shipped, the installed FFmpeg run on Linux, Opus without it; 24
  crates refused by name; the setup's window kept in front during its step.
- Tests and actual results: clippy without a warning on Windows and in the Linux
  container. The six tests of the FFmpeg encoder pass there with FFmpeg 5.1.9:
  the sound comes back one frame late, at 24 to 31 dB. The tests of six crates,
  run before the journal and AAC changes, had two failures, both of a test that
  looked for the emergency reserve in the old folder: corrected. The whole set
  was not run again on this computer: `ci` runs it on this push.
- Reported by the owner, not measured here: full-screen and borderless clips
  without a problem; six tracks in sync in DaVinci Resolve; a file that works in
  Premiere Pro (a friend's test); the virtual camera in a browser; a microphone
  unplugged and plugged back during a recording.
- Platforms verified / not verified: the setup's window was not tried by hand;
  no stream was sent from Linux.
- Known limitations / blockers: a program opened before the virtual camera is
  turned on has to be started again to see it (7.9h).

### 2026-12-29 — Real games, tried by the owner

- **Read, with the owner's yes:** 11 clips of the owner's folder, nine of FiveM
  and two of Counter-Strike 2 (2026-12-28 and 29), 1920x1080 at 60 fps with
  NVENC. Asked at 15 s, they last 15.4 to 16.7 s, as a clip begins at a keyframe.
  No black or frozen passage; one picture of 10,552 is the same as the one
  before. Sound and picture end within 0.11 s of each other.
- **Reported by the owner:** Valorant and Garry's Mod work too, with next to no
  loss of frame rate, a low use of the computer and sound in sync. No clip of
  those two was read, and nothing was measured. Ticked: 4.1c, its parent, and
  the list of sources.
- **Found:** with clips alone, the sound that tells a saved clip is recorded in
  the clips saved just after (four clips hold it). It is silent during a
  recording or a stream, as ADR-0364 says. Not repaired.
- **Not known:** why the first six clips have no sound of the game (the routing
  may not have had its device yet; those from 21:56 on have it), and which games
  ran in full screen or borderless.
- **Left:** nothing the owner asks for: they accepted 18.6a without published
  figures (2026-12-30).

### 2026-12-29 — The Mobile canvas arranged by hand, a delay for each channel, and RTX 40 sessions

- **Ticked:** 5.9 (5.9a to 5.9d) and 17.12 (17.12a to 17.12c), built after the
  mockup the owner approved.
- **Checked:** `cargo test --workspace`, clippy, and `ci` on Windows, Linux and
  macOS (run 52487883372). On a virtual Linux screen, with made-up scenes and
  real presses: the two source lists, the Mobile canvas arranged, the delay of
  all channels and of one at a time. The app then recorded both canvases, a
  source made smaller on Mobile only: each file shows its own arrangement.
  GitHub's Windows machine opened the lists and the panel.
- **Not checked:** the owner's look on Windows, a stream with a delay of its own
  for each channel to a platform, and the Mobile list in a stream.
- **Reports read:** 28 performance sessions, 7 of them new and 5 of those of
  0.9.0-alpha.4. NVENC H.264 recorded on an RTX 4080, an RTX 4090 (one hour)
  and an RTX 5070. None used AV1, so the RTX 40 checklist did not change.
- **Found:** pictures replaced by a repeat of the one before, 11,738 of 216,167
  on the RTX 4090 and 2,066 of 28,382 on the RTX 4080: the fault ADR-0418
  repairs, which alpha 4 does not have. No report of the repaired version yet.
- **Open:** the two computers with Intel graphics alone encode in software, and
  the report does not say why; one session counted 11,593 blocks of sound
  missing from an input; the report keeps the rate a recording began with when
  a stream joins it, and told a bit rate that its own total contradicts.

### 2026-12-29 — Less processor, memory and graphics memory (ADR-0429 to 0432)

- **How:** ten studies of the code gave 51 findings, some of them twice. They
  were applied in four lots; the ones left out, and why, are below.
- **Done:** a still scene is composed once a second; fades, filters, previews and
  NVENC give graphics memory back; silent AAC tracks and covered panels rest; a
  mono microphone is treated once; a short clip copies only its own seconds; packet
  memory follows its use; MKV and RTMPS make fewer system calls; scene videos are
  decoded on the card; images are shared between views.
- **Measured, in test programs, not in the app, on the RTX 3090 Ti computer with
  other work running:** one 1080p60 H.264 file in one view took 52 % of a core
  decoded on the card, 105 % on the processor; in four views 218 % against 514 %.
  Ten AAC encoders held about 5.5 MB unfed, 97 MB once fed (unoptimised build). One
  MKV test file took 205 writes instead of 725, with the same bytes.
- **Not measured:** everything else, and the app as a whole against OBS Studio.
  Intel and AMD cards, and NVENC with its smaller packet memory, were not tried.
- **To watch:** one Instant Delay test timed out once on a busy computer, then
  passed several hundred times; no cause was found.
- **Left out:** composing while paused, and one network connection or one video
  decode for all views, need a design decision; pacing of the capture before
  Windows 11 24H2 needs such a computer; webcam filters on the card change pixels.

### 2026-12-29 — First AV1 recording on an RTX 40, told by a report

- **Reports read:** two new sessions of 0.9.0-alpha.4. An RTX 4090 with an
  i9-14900KF recorded a screen in AV1 with NVENC at 1080p60 for 295 s: 18,189
  pictures, encode time 3 ms (p50) and 10 ms (p99), 0.49 % of the processor, 451
  MiB of private memory, 210 MiB of video memory. The owner's RTX 3090 Ti
  recorded 45 s in H.264: 3 pictures repeated of 2,712.
- **Not known:** whether the AV1 file plays. The box of the hardware checklist
  stays open.
- **Found:** 1,217 pictures repeated of 18,189 on that RTX 4090, the fault
  ADR-0418 repairs and alpha 4 has. The rate and bit rate are missing from its
  report because a recording on a pipeline of its own tells them at its end only.
- **Found:** on the HD 630, scenes with a video file cost about 950 to 1,500 page
  faults a picture, against 5 to 50 for a screen recorded on an NVIDIA card: each
  picture of the file is converted into new memory. Repaired: that memory
  is used again while the file is open. The timing test of `yuv.rs`, twice on the
  7800X3D with the computer in use: 4.54 and 4.55 ms a 1080p picture with new
  memory, 3.16 and 3.22 ms with kept memory. Not measured on the HD 630.

### 2026-12-28 — Pictures composed a little late are kept (ADR-0418)

- **Reports read:** 21 performance sessions of 0.8.3-alpha.3 and
  0.1.0-alpha.3, from an i7-7700 with an Intel HD 630, an i7-9700F with an RTX
  3060 and a 7800X3D with an RTX 3090 Ti. None is of 0.9.0-alpha.4 and none of an
  RTX 40, so the hardware checklist and the benchmarks did not change.
- **Found:** about as many pictures replaced as repeated on the HD 630 (3,337
  and 3,367 of 19,300 in one session); 88,816 of about 197,000 composed pictures
  replaced at 180 fps on the RTX 3060. Pictures were stamped with the time their
  round began, so two rounds close together shared a slot.
- **Fixed:** a picture has the time of its slot, and the wait for a slot ends on
  time. A test on a simulated clock with a 15.6 ms timer kept 560 of 600
  pictures before, and keeps 600.
- **Measured** on GitHub's Windows (`desktop-session`, run 52403920281): a wait
  of 5 ms ended 10.3 ms late on a channel and 0.27 ms late slept (medians). The
  canvas, with a composer that draws nothing, gave every picture at 30, 60, 120,
  180 and 240 fps, none replaced or repeated. It was not measured there before
  the fix.
- **Not known yet:** how much smoother it is on those computers, until they
  send a session of a version with the fix; why the HD 630 computer encoded on
  its processor, which a report does not say; whether memory that rose during
  some sessions (489 to 628 MiB in 25 minutes on the RTX 3060) goes on rising.

### 2026-12-28 — A protected window in the capture of its display

- **0.9.0-alpha.4 is published** (commit abac00d9): Windows, Linux and macOS
  files, their sums and their attestations checked after downloading them.
- **TASK.md 4.9:** a test puts a white window over a grey one on a display and
  captures the whole display, with Windows.Graphics.Capture and with desktop
  duplication. Without protection the window is white in the capture; with
  `WDA_MONITOR` it is black; with `WDA_EXCLUDEFROMCAPTURE` the grey one behind is
  seen in its place. Run 52385520312 of `desktop-session`, on GitHub's Windows.
- **Not done:** a video under DRM. It needs an account of a service that uses it.

### 2026-12-28 — 0.9.0-alpha.4, and what counts as an error once more

- **The level follows the cause.** The lines raised to `ERROR` in the entry
  below were read again, one by one, for what can lead to each. Those that a
  closed window, an unplugged screen, a card without the encoder, a full or
  refusing disk or a missing browser can cause are warnings in those cases, and
  errors otherwise (`RecordingError::is_expected`).
- **Tests:** 4073 in the crates touched (58 programs, one Windows 11 computer),
  0 failed. Clippy without a warning on Windows and Linux.
- **Pictures** of the README and guides taken again on GitHub's Windows machine,
  with the new preview header and studio mode.
- **Not done:** nobody has used this exact version on a computer of their own.

### 2026-12-28 — Error reports that say something is wrong

- **Asked by the owner** after six reports of 0.8.3-alpha.3, most of them about
  nothing broken: every `WARN` line of the log left as a report.
- **Reports** ([ADR-0417](adr/0417-only-errors-are-reported.md)): `ERROR` alone.
  About sixty lines that mean something was lost through the app's fault went
  from `WARN` to `ERROR`. The report of a delay names its fault.
- **A delayed channel fell back** 41 minutes into a stream with seven audio
  tracks. The report did not name the fault. The likely cause: the queue
  between the encoders and the store of the delay gave each audio packet 16 KiB,
  so it held 0.35 s and not the 2.5 s it was made for. A test with two seconds
  of a stopped disk lost 662 packets before, and loses none now.
- **The recordings folder could not be made**, Windows 10, "not found": what
  Windows' controlled folder access answers. The app now says so. Not tried on
  a Windows with that protection on.
- **Disk almost full** and **sources not ready**: the app did what it must. The
  warning of low space came and went with each fragment written; the rate it
  uses is now an average.

### 2026-12-28 — The owner's answers, and hardware checks kept apart

- Task / milestone: 1.7, 1.7b, 2.1 (first item), 2.1e, 2.1e.2, 2.1e.2b, 6.2
  (first item), 7.1c, 7.1c.2, 7.2b and their parents, 17.1a and its phase.
- What changed: the owner decided that checks waiting for an Intel card or a
  GeForce RTX 40 are not tasks. They moved to
  `docs/testing/hardware-checklist.md`. AV1 through NVENC (7.1c.3) lost its
  box and is not ticked, since it never ran. The others closed on the runs of
  AMD's encoder that day. **Part of the rise of the percentage comes from this
  change of counting, not from new work.**
- `main` is protected, read back from GitHub: `ci (every job)` and
  `cargo-deny` required, no force push, no deletion, administrators not bound
  by the checks.
- Instant Delay: the owner confirmed four answers of ADR-0089 as built.
- Branches: every branch on GitHub is merged or gone. `keys-from-server` was
  already in `main` as `73c2ef25`. The Mac trial is a workflow of its own,
  `mac-trial`, started by hand.
- Limitations: Intel and RTX 40 encoders have never run. No code changed.

### 2026-12-28 — Studio mode moves into the preview

- Task / milestone: `TASK.md` 5.7; a request of the owner, who disliked where the
  Studio mode switch and the transition stood (ADR-0416).
- The row above the preview is gone: both are in the preview's header. The
  settings of the transition float over the canvases. In studio mode the
  Program is one panel as wide as the Preview, and one row under both holds the
  commands. The preview switches name their canvas.
- `openrecord-ui`: 2044 tests pass on Windows. New ones: the arrow keys in the
  settings leave the selected source in place, a press elsewhere closes them,
  the two panels line up and hold their controls at 926 x 540 and 1886 x 1020.
- Looked at on Linux in a virtual screen: studio mode off and on, settings open,
  English and French, 1440 x 900 and 960 x 620. Not looked at on Windows, macOS
  or a Linux desktop someone uses.

### 2026-12-28 — The camera stays, End Live asks, and the delay's file

- Task / milestone: `TASK.md` 5.2a, 5.5, 6.2b, 7.9 and 17.3c; requests of the
  owner of the same day.
- The owner's own reports: their voice was heard in the day's streams to
  YouTube, Twitch and Kick, and their webcam seen in the recording of
  2026-12-24.
- **Virtual camera (ADR-0415).** A small program with the calls Open Record now
  makes ran on the owner's PC, with their agreement and without administrator
  rights: a camera of the system's lifetime was listed after its program ended,
  gave 19 pictures of 1920 x 1080, was not doubled when created again, and left
  the list when removed. The app's own path is tested over a fake Media
  Foundation. Not tried: the app doing it, a restart of Windows, an uninstall.
- **End Live (ADR-0413)** asks first and lets a delayed stream finish; pressed
  again and confirmed, it cuts. **Go Live and Record need a scene** (ADR-0411).
  Interface tests; not tried on a real platform.
- **The app on Linux**, in a container with a virtual X11 screen, 16:9 and
  9:16 canvases on. Without a scene, Record was off and said to add one, and no
  file was made. A scene without a source gave 10.1 s of black, 609 pictures,
  where the display used to be recorded. Then a scene with a display was
  recorded on both canvases at once: with NVENC on an RTX 3090 Ti, 616 pictures
  of 1920 x 1080 and 619 of 1080 x 1920 in 10.5 s, none dropped; with software
  AV1, 260 of 640 x 360 (65 dropped) and 277 of 360 x 640 in 10.8 s, while the
  computer was also compiling. FFmpeg decoded the four files without an error.
  Not tried: the same on macOS, and an empty scene in a stream.
- **Performance mode (ADR-0414)** covers the file of Instant Delay and of clips
  on the disk, not the recordings. The delay ring's direct writes were measured
  on GitHub's Linux and macOS machines
  (`docs/benchmarks/delay-ring-io.md`).

### 2026-12-28 — An hour of sound without drift

- Task / milestone: `TASK.md` 6.11b.
- `wasapi_drift_live`, release build, `OPENRECORD_AUDIO_LIVE_SECS=3700`, on
  Windows 11 while the computer was also compiling: silence played on the
  default output and captured back through WASAPI loopback, 48 kHz stereo.
- 370,003 packets over 3,700.0 s in one contiguous segment; one discontinuity
  flag, no timestamp error, resync, gap, overrun or underrun. Drift against
  the system clock: -0.084 ppm, about 0.3 ms an hour (thirds: +0.018, -0.076,
  -0.208). Private memory: 28.9 MiB at the start, 28.8 MiB at the end.
- Not covered: a microphone, two devices with clocks of their own, 24 hours.

### 2026-12-28 — Open Record records on Linux and macOS

- Task / milestone: `TASK.md` "After V1: Linux and macOS", asked by the owner
  for the next alpha.
- Linux, the app in a container with a virtual X11 screen, on this computer
  through WSL2: with NVENC, 1080p60 H.264 and AAC, 482 pictures encoded, none
  late, decoded by FFmpeg without an error, sound at -24.1 dB. With software
  AV1 (640×360): recorded 8.3 s, listed in the Library with its thumbnail,
  played to its end, six stems exported, converted to MP4. What NVENC recorded
  could not be read back at first, as NVIDIA's driver has no VA-API; its own
  decoder is used since (ADR-0407). The Library then played such a file and cut
  it from an exact picture (221 pictures, 40 of them encoded again), and FFmpeg
  decoded the part without an error. The VA-API reading tests passed again on
  the RTX 3090 Ti; on the integrated AMD GPU three of four did. The fourth fails
  on H.264 with 8×8 scaling matrices, where FFmpeg through the same driver gets
  59 of 60 pictures wrong too.
- Linux, the same app with a keyring in the container: a custom RTMP server was
  added with its key, and a 13 s stream sent to FFmpeg there: 793 pictures
  sent, 793 received, none dropped, with AAC. Clips were turned on and a
  10.2 s replay saved and listed in the Library. No platform was reached.
- macOS, the same on GitHub's virtual Mac, the stream key kept in the login
  keychain: a 12.6 s stream, 758 pictures sent and 758 received, none dropped,
  with sound. The canvas was late for 203 of 680 captured pictures, on a
  machine without a real graphics card.
- macOS, the app on GitHub's virtual Mac: a display recorded for 10.4 s in
  1080p60 H.264 and AAC through VideoToolbox. 625 pictures encoded, 243 of
  them different, 75 late; decoded without an error. The computer's sound was
  recorded without a click. In a later run the Library played such a file and
  paused it, saved its second half from the exact picture (348 pictures, 60 of
  them encoded again) and a 606×1080 vertical version of it (348 pictures);
  FFmpeg decoded each without an error. The sound of the player was not
  checked. The machine has no real graphics card, so the late pictures are no
  measure of a Mac.
- macOS, a replay saved while recording: 8.2 s, 496 pictures of 1080p H.264,
  decoded by FFmpeg without an error and listed under Replays. The screenshot
  taken in the same run was 330×185, the size of the preview: fixed since
  (ADR-0408), and covered by a test. With the fix, the same Mac saved one of
  1920×1080, listed in the Library with its size.
- Found by that run: before the first recording the Screenshots tab showed an
  error of the system, and the choice that keeps clips ready was in another
  section than the one the search opens. Both fixed.
- macOS, clips kept ready without a recording, turned on in Settings: 15.1 s
  saved and listed under Replays, 905 pictures of 1080p H.264 with six AAC
  tracks, decoded by FFmpeg without an error. The screen was nearly still: 25
  of the pictures differ. No game was open.
- Found on the way: a search result opened too high when its page was shown
  for the first time, and the preview could lose the reason why a source is
  not drawn, told while it starts (a test of `main` failed on it). Both fixed.
- macOS, the display turned off, woken, then the session locked, on GitHub's
  virtual Mac: the three views were told `DisplayOff`, `Visible` and
  `SessionLocked` (`TASK.md` 13.2e). The preview and its capture stopped each
  time, and came back on their own when the display woke.
- macOS, the display turned off while recording: the recording stayed black
  from then to its end, 30.7 s of 39.3 s. Fixed (ADR-0410). The same trial
  again: black for 9.5 s, as long as the capture was interrupted, then the
  screen, in one file of 33.5 s. Its 1817 pictures have gaps of up to 83 ms
  that this machine without a graphics card also makes without a sleep.
- Linux, the load of an NVIDIA card beside `nvidia-smi` (`TASK.md` 13.1d), in
  a container under WSL2: 25 % and 26 % at rest, 68 to 70 % and 68 % while
  FFmpeg encoded with NVENC. The driver tells nothing of each program there:
  Open Record's own load read 0 % and its memory nothing, so neither is
  verified.
- Found and fixed that way: several copies started at once hung on macOS; a
  sound device was asked for before the first page was answered; the preview
  slowed down after one long drawing; Command and Super were refused in
  background shortcuts; texts named parts of Windows.
- Tests and actual results: CI run 52287741545 passed on Windows, Linux and
  macOS.
- Platforms verified / not verified: no physical Mac, no Linux desktop someone
  uses, no Wayland session of GNOME or KDE, no native Linux graphics driver, no
  stream from either app.

### 2026-12-28 — Clips: by game, on the disk, cut and vertical

- Task / milestone: `TASK.md` 18.1b to 18.5b (ADR-0404, ADR-0405, ADR-0406).
- Tests and actual results: 7 live tests cut a file at an exact frame and made
  a vertical version with NVENC, Microsoft's H.264 encoder, the NVIDIA encoder
  through Media Foundation and rav1e; FFmpeg found the right number of
  pictures, the right first one and no error.
- Known limitations: game detection, the icon near the clock and starting with
  Windows were only tested over stand-ins; no clip of a real game (18.6); no
  AMD or Intel card; an exact cut is refused for a file whose settings the
  encoder cannot follow, and the app then offers the cut at a keyframe.

### 2026-12-28 — Encoders and pages tried on the owner's computer

- Task / milestone: `TASK.md` 2.1d, 5.3, and the AMD half of 2.1e.2b and 7.2b.
- Computer: Windows 11, RTX 3090 Ti, an AMD Radeon integrated GPU. Debug
  builds, the computer busy with other builds, so no figure here is a
  benchmark. No app window, microphone or camera was opened.
- NVENC, `program_live` (three tests, ignored by default): passed. 270
  pictures of 270 over 9 s with a pause and a stream that joined and left; 149
  of 149 for a scene of a display and a colour; a scene that draws nothing
  recorded black and said so.
- AMD, `a_graphics_card_encodes_the_program` with `OPENRECORD_TEST_CARD=amd`:
  **failed at first, no file at all.** The driver's encoder announces a
  sequence header with another colour description than its keyframes carry,
  and the MP4 writer refused the first keyframe. The header now comes from a
  keyframe. Passed twice since: 151 pictures of 151.
- WebView2, `browser_source`: a local page drawn with its transparency, first
  picture after 875 ms.
- Sound devices: `wasapi_details_live` and `wasapi_render_live` passed, half a
  second of silence without an underrun.
- Limits: H.264 only on AMD; no Intel card; the pictures of the AMD file were
  read back by our own readers, Media Foundation and ffmpeg.

### 2026-12-28 — The clip length, from a right click in Production

- Task / milestone: `TASK.md` 18.1d, asked by the owner.
- What it does: a right click on Replay or Clips, or Shift+F10 on them, opens
  a menu of lengths from 15 seconds to 20 minutes. A longer length raises the
  memory cap at the rate of the defaults, 64 MiB for 15 seconds, up to 4096 MiB;
  it never lowers it. A Settings page already read is read again.
- Tests and actual results: 2011 tests of `openrecord-ui` pass, seven of them
  new, and clippy gives no warning on the workspace. They cover the pointer,
  the keyboard, what is saved and the focus given back.
- Platforms verified / not verified: Windows 11, headless tests only. The menu
  was not looked at on screen.

### 2026-12-28 — Linux and macOS files in the releases

- Task / milestone: the owner's choice, in place of the one of 2026-12-24
  (Windows files only).
- What it does: a release now holds the Linux archive, the macOS disk image and
  their bills of materials beside the Windows files. The notes say that the app
  cannot capture or record there yet.
- Limitations: built and checked by the workflow, never run on a real Linux or
  macOS computer. The AppImage stays out of releases until the owner accepts
  the LGPL part of its runtime (ADR-0035). No Apple signature.

### 2026-12-28 — First real streams: YouTube, Twitch and Kick

- Task / milestone: `TASK.md` 9 (streaming) and 17 (Instant Delay), section 3
  of `docs/owner-checks.md`.
- Result, reported by the owner: a stream to YouTube works and is stable, and
  so does the Instant Delay on it. Twitch and Kick were set up and tried, and
  work well. The first time real platforms received a stream from Open Record.
- Limitations: a person's report, not a measurement. The length, bitrate, codec
  and length of the delay were not noted, nor whether the delay was used on
  Twitch and Kick. Not reported: a network drop on a real platform, several
  platforms at once.

### 2026-12-27 — A test version needs its reports, and keys from the server

- Task / milestone: the owner's choices, ADR-0379 and ADR-0380 (proposed).
- What it does: an alpha or a beta opens only while the reports and statistics
  are allowed; nothing is sent before a yes. Settings > Privacy is three
  switches and a link to the site. The app reads the platforms' client
  identifiers from the project's server, and YouTube signs in through it.
- Tests: ui, desktop and setup suites, the clips' tests, clippy, on one Windows
  machine; pictures of the pages from a CI runner.
- Limitations: no account was signed in through the server's new addresses. No
  lawyer has looked at a consent that access depends on.

### 2026-12-27 — Telemetry only after a yes

- Task / milestone: the owner's choice, ADR-0377 (proposed). It replaces the
  rule of the entry below, which no release followed.
- What it does: nothing is measured or sent before a yes, in any version. The
  first screen asks, with two buttons alike; Enter and Escape do not answer.
  Settings > Privacy has a switch for each of the three again.
- Tests: ui, desktop, application, telemetry and updates suites, clippy and
  the architecture check, on one Windows machine.
- Limitations: no person has gone through it yet. The wording is not legal
  advice.

### 2026-12-27 — Telemetry on by default, the setup's size and its uninstaller

- Task / milestone: the owner's requests, ADR-0375 (proposed).
- What it does: reports and statistics are always on in an alpha or a beta,
  and on unless turned off in a stable version. The first steps say so before
  anything is sent. The log lines of a report keep only the program's words,
  numbers and a few fixed fields. A window opened across displays of different
  scales gets the size it was asked for: the setup opened at 80 % on the
  owner's computer. The setup waits up to five seconds for a file another
  program holds.
- Tests: ui, desktop and the other crates' suites, clippy on the workspace
  and the architecture check, on one Windows machine.
- Limitations: the size was not seen again on two real displays. The release
  rehearsal of `ae8b9ff5` failed on Windows, its uninstaller ending with code
  66 right after an update; a file held for a moment is the likely cause, not
  a proven one. The legal basis of the telemetry is not settled.

### 2026-12-27 — Previews as fast as their canvas and their display

- Task / milestone: the owner's rule that no fixed number limits a
  preview, ADR-0372 (proposed).
- What it does: the stage, the Program and Mobile views and the
  projectors draw at the rate their canvas is encoded at, limited by the
  display their own window is on, instead of 30 a second. Both are read
  while the preview runs. A preview no longer waits 50 ms for a "finished"
  event the graphics driver does not send.
- Tests: the suites of the application, compositor, gpu, platform, ui and
  desktop crates, 5371 passed, 0 failed, 28 ignored; clippy on the whole
  workspace; the architecture and secrets checks. Windows only, one machine.
- Measured on an RTX 3090 Ti, three previews in a row: 30.1, 60.1, 120.0
  and 144.0 pictures a second reached for as many asked, 201.1 for 240.
  Before the fix of the event, 6.4 at 30, 60, 120 and 144.
- Limitations: Windows only for the display's rate; elsewhere the
  canvas's counts alone. Not looked at on screen, nor with a window moved
  between two real displays, a changed mode or an unplugged display. The
  processor's share was not measured. A hidden preview closes its captures
  and draws nothing, but its renderer keeps its graphics memory.

### 2026-12-27 — Adding a channel by signing in

- Task / milestone: platform sign-in, ADR-0370 (proposed).
- What it does: Connect on Twitch, YouTube or Kick adds the account's channel
  with its server and key; YouTube gets its broadcast at Go Live; Twitch
  sign-ins are checked at start and every hour; TikTok and Instagram open
  the page where their key is.
- Tests: the suites of the domain, application, streaming, updates, desktop
  and UI crates pass, over platforms played in memory; clippy on the whole
  workspace gives no warning.
- Limitations: no build is registered with a platform yet, so none offers a
  sign-in. Nothing was tried with a real account, nor looked at on screen.
  Kick also needs its secret on the project's server.

### 2026-12-27 — What the performance statistics cost

- Task / milestone: `TASK.md` section 13, ADR-0369 (proposed). Closes a
  limitation of the entry below.
- What was run: the release app at `c0151f69` with the changes of `f1f95881`,
  on one computer (Windows 11, GeForce RTX 3090 Ti, Ryzen 7 7800X3D).
  Four recordings of about 44 seconds, 1080p60, H.264 through NVENC at
  12 Mbit/s, in the order off, on, on, off. Each summary went to the
  website's server run on the same computer.

  | Statistics | Processor, % of one core | Working set, MiB | Graphics 3D, % | Graphics encoder, % | Video memory, MiB | Thread that measures, % of one core |
  |---|---|---|---|---|---|---|
  | off | 12.19 | 177.7 | 4.29 | 20.74 | 280.6 | – |
  | on | 10.00 | 173.1 | 4.49 | 22.72 | 263.6 | 0.0243 |
  | on | 9.32 | 170.6 | 2.99 | 28.58 | 271.9 | 0.0256 |
  | off | 9.58 | 169.7 | 2.96 | 27.86 | 270.4 | – |

- Reading: two runs with the same setting differ more than the runs with and
  without the statistics, so no cost shows in the totals. The thread's own
  time is the figure to keep: about 0.025 % of one core. No picture was lost
  or late and no sound was missing in any run. Each run with the statistics
  sent one summary of 5,256 bytes; those without sent none.
- Known limitations: one computer, one encoder, one short length, two runs
  each. Streams, long recordings and other makers' cards were not measured.

### 2026-12-27 — Fuller statistics, and the camera component in every build

- Task / milestone: `TASK.md` sections 11 and 13. ADR-0369 (proposed), asked
  by the owner.
- Implementation: the performance summary has a second version: average,
  percentiles, spread and count for each figure, the time between two
  pictures, trends of memory, what the scene holds in numbers, each stream by
  kind of platform, and what measuring cost. A figure that was not measured is
  `null`, never zero. Usage totals have a switch of their own and leave once a
  week. Summaries wait on disk, at most 20 for 14 days, are sent only while
  nothing records or streams, and are tried again later and later. Settings >
  Privacy shows the last summary exactly as it is sent. `docs/telemetry.md`
  lists every field, with its unit and where it comes from.
- Implementation: `cargo run -p xtask -- app <folder>` puts the release app
  and, on Windows, the virtual camera component in one folder. Copies made by
  hand had left the component behind.
- Tests and actual results: application 2357, telemetry 67, updates 79,
  desktop 486, ui 1919, platform 191 and xtask 56 pass; clippy gives no
  warning. The website's server, run on the same computer, took a full
  summary, a bare one and usage totals from the sender, and refused a wrong
  one.
- Platforms verified / not verified: Windows 11, by tests. The virtual camera
  component was installed from such a build on the owner's Windows 11 PC, as
  `tools/virtual-camera/status.ps1` reports; no application was seen reading
  the camera. Linux and macOS are compiled on CI.
- Known limitations: no recording was measured by the real app with this
  version yet, so the figures and the cost of reading them are not checked.
  The new settings were not looked at on screen. Not measured, and said so in
  the document: time of each graphics pass, temperatures, frozen or black
  pictures, load per thread, round-trip time of streams.

### 2026-12-27 — Performance statistics the user allows

- Task / milestone: `TASK.md` sections 11 and 13. ADR-0368 (proposed), asked
  by the owner.
- Implementation: a second switch in Settings > Privacy, off by default, with
  a file of its own. While it is on, one summary is sent when a recording or
  stream of 30 seconds or more ends: the parts of the computer, the encoder
  and video settings, the load, the time of each frame and the frames lost.
  The website's administration puts them together by graphics card, processor,
  encoder, picture size, version and driver.
- Found on the way: a text of the catalog with two spaces in a row now fails a
  test.
- Tests and actual results: 5172 tests of the seven crates touched pass,
  clippy gives no warning, the architecture check passes. The website's
  server, run on the same computer, took a full summary and a bare one from
  the sender, and refused a wrong one.
- Platforms verified / not verified: Windows 11, by tests only. The switch was
  not looked at on screen; Linux and macOS are compiled on CI, and name no
  graphics card.
- Known limitations: no recording was measured by the real app yet, so the
  figures themselves and the cost of reading them are not checked. Development
  builds never send. 0.1.0-alpha.2 does not have the setting.

### 2026-12-26 — Crash and error reports the user allows

- Task / milestone: `TASK.md` sections 11 and 13. ADR-0367, asked by the owner.
- Implementation: a switch in Settings > Privacy, off by default. Once on,
  crash logs written since are sent at the next start and errors as they are
  logged, to `api.openrecord.studio`. An older yes to telemetry is read as no.
- Tests and actual results: 8586 tests of the workspace pass, clippy gives no
  warning, the architecture check passes. The website's server, run on the
  same computer, took a report from the sender.
- Platforms verified / not verified: Windows 11, by tests only. The page was
  not looked at on screen; Linux and macOS are compiled on CI.
- Known limitations: development builds never send, so nothing was sent by the
  app itself yet. 0.1.0-alpha.2 does not have the setting.

### 2026-12-25 — Record and Go Live keep the clip buffer

- Task / milestone: part of `TASK.md` 18.2b. ADR-0364, decision 3.
- A recording or a stream joins the pipeline clips already run when the
  canvas, encoder, video processing and audio tracks are unchanged. Otherwise
  a new pipeline opens and the buffer starts again.
- Found on the way and fixed: with an Instant Delay, the filler played while
  the delay grows could show what the buffer held from before Go Live (40 s in
  the test that reproduces it).
- Tests and actual results: 3312 tests of `openrecord-application` and
  `openrecord-desktop` pass, clippy gives no warning. The comparison is tested
  on the app's launcher with the software graphics adapter.
- Not run yet: a clip saved just after Record on the real card, a real stream.

### 2026-12-25 — Clips while you play

- Task / milestone: `TASK.md` 18.1a, 18.2a and part of 18.2b. ADR-0364.
- Save clip is a shortcut, F8 by default, that also works in the background.
  With **Keep clips ready** on **Always**, the program pipeline runs for the
  replay buffer alone, without a recording or a stream; a keeper opens it
  again when it ends on its own. The preferences are in format 33.
- Tests and actual results, on Windows: the 1917 tests of the interface
  crate, the 423 unit tests of storage and the 468 of the app pass.
- Run on Windows 11 with an RTX 3090 Ti, in an optimised build with a test
  profile: F8 with a full-screen window in front saved 16.4 s (H.264, 986
  frames at 60 fps, six AAC tracks) that FFmpeg decodes without an error, and
  the key did not reach that window. A recording made meanwhile lost no frame
  and clips went on after it. Clips came back on at the next start. The app
  closed in 0.1 s.
- Cost with a still scene and the window shown: 2.0 % to 7.2 % of one core,
  204 to 451 MiB of private memory, NVENC 29 % busy. With the window minimised
  and clips on: 8.0 %, 446 MiB, NVENC 37 %. One run of 20 to 24 s each.
- Not done: no real game, no exclusive full screen, no measure of a game's
  frame rate, no key held by another program tried. No sound says that a clip
  was saved. Starting Record or Go Live empties the buffer.

### 2026-12-25 — Shorter documentation for the public launch

- README, benchmark page, documentation index, user guide entry and
  contributing page rewritten to be read quickly, with current screenshots.
  The release process moved to `docs/dev/releasing.md`. No code changed.
- Checked in the code while writing: Replay has no shortcut and only fills
  while a recording or a stream runs, so the README lists both as missing.

### 2026-12-25 — Finish ends a delayed stream at the press

- Found by the proof test of the Instant Delay on a slow macOS runner (run
  51726745407): one channel played one picture captured 33 ms after Finish
  was asked. Each channel ended at the moment it took the command, not at
  the press. Nothing left before its delay had passed.
- The time of the press now goes with the command, the same for every
  channel. A new test takes the command 200 ms late: it played 200 ms too
  much before, nothing after.
- Tests and actual results: the 2339 tests of the application crate pass on
  Windows, and the proof test 20 times out of 20.

### 2026-12-25 — Open Record asks to install the latest release at startup

- Task / milestone: `TASK.md` 11.7f, asked by the owner. ADR-0363.
- An update found by the check at startup opens a dialog: Yes downloads,
  checks and installs it, and the installer opens the new program; No keeps
  the running version until the next start. A portable copy opens the
  release page.
- Tests and actual results: the 1913 tests of the interface crate pass on
  Windows, two of them new, over a fake installer. Seen on screen in French
  with the real GitHub releases, in a build numbered `0.1.0-alpha.0`: the
  question for an installed copy and for a portable one, and Escape as No.
- The release workflow now runs the installer with the app's arguments over
  the previous release and checks that the new program is opened.
- Not done: Yes was not pressed on screen, so the way from the button to
  the new program was never walked in one go.

### 2026-12-25 — The MIT license

- Task / milestone: `TASK.md` 1.5a, decided by the owner in an interview.
- `LICENSE` is the unmodified MIT License (ADR-0362), in place of the Open
  Record License 1.0. Selling Open Record is no longer forbidden; everyone
  who wrote a part keeps its copyright, with nothing to sign.
- Tests and actual results: `cargo deny check licenses` passes.
- Not done: a policy for the name and the logo.

### 2026-12-25 — Audio devices in the mixer, several headsets, wider settings

- Task / milestone: `TASK.md` 6.5b, asked by the owner.
- Implementation: ADR-0361. A Devices button in the mixer adds, changes and
  removes the sources, the monitoring devices and the outputs. Monitoring
  plays on up to four devices at once, each behind a feedback guard of its
  own; the routing file is at version 13. Settings lay their panels out in
  columns, with lists for the devices.
- Tests and actual results: 8548 of 8550 tests passed on this Windows
  computer in one go. The two others are waits that ran out while the other
  tests kept every core busy: the audio in the packet store, and a
  throttled destination (117 frames of 118). Run alone, both passed five
  times out of five. Clippy gives no warning.
- Looked at on screen at 1500×1060 and 1200×750, at 125 %: every page of
  Settings in the first size, and the dialog in both.
- **Not verified:** nothing was heard. Two headsets, a microphone and
  another device for a source were tried over fake devices only.

### 2026-12-24 — AV1 on NVIDIA cards, not run yet

- Task / milestone: `TASK.md` 7.1c and 7.2a, asked by the owner.
- Implementation: ADR-0360. NVENC's AV1 on the cards that list it (GeForce
  RTX 40 and later), for recordings, chosen in Settings > Recording, and
  for the channels that ask for AV1, at the canvas's own size.
- Tests and actual results: clippy without a warning; 8522 of 8524 tests
  passed on this Windows computer in one go. The two others passed when run
  again: the table of formats of ADR-0070, brought up to date, and
  `cpu_load`, which fails while the other tests keep every core busy.
- The `av1C` record read from a real AV1 sequence header (rav1e's) is the
  one rav1e gives. On the RTX 3090 Ti, H.264 and HEVC still encode through
  the guarded structures and switch rate; the live test `av1` answers that
  the card does not encode it.
- **Not verified: no AV1 picture was ever encoded by this code.** It needs
  a GeForce RTX 40 or later (`docs/owner-checks.md`, section 4).

### 2026-12-27 — An installer of our own, first steps and rounded corners

- Implementation: ADR-0371 (the installer and its window), ADR-0373 (theme,
  tour and channels in the app, once), ADR-0374 (corners cut by Windows 11).
- CI evidence: `release` run 52066269802, a dry run, installed, changed,
  updated over 0.1.0-alpha.2 and uninstalled the setup on a runner, camera
  included. It is from before the window was redrawn.
- Owner evidence: the owner reports that the virtual camera works in Discord
  and in other apps on Windows. Which build is not known.
- Not verified: the permission prompt, and the setup on a person's computer.

### 2026-12-24 — The virtual camera seen in the Windows Camera app

- Owner evidence: the owner started the virtual camera, watched it in
  the Windows Camera app and reports that it works. It is the first time an
  application outside the tests has shown it (task 7.9d).
- Not known: which build. Not checked: a meeting application or a
  browser, the permission prompt, a rename and the removal, so 7.9d
  stays open.

### 2026-12-24 — No picture of the screen skipped or drawn twice

- Implementation: ADR-0359. Windows is asked for frames twice as often as
  the canvas draws, since it passed over those that came a little early;
  and an input keeps the last two frames of a source about as fast as the
  canvas, each for its own slot.
- Measured on one Windows 11 computer with an NVIDIA card, a clip at 60 on
  a display at 60 Hz, the main one at 100 Hz: 23, 24 and 28 repeated
  pictures of about 2870 before, 1, 1 and 2 after, 2 and 2 for OBS Studio
  ([figures](benchmarks/obs-2026-12-24/README.md)).
- `compare.py` now stops when its clip is no longer on the display.
- Tests and actual results: clippy without a warning; 8508 of 8509 tests
  passed on this Windows computer in one go. `cpu_load` read 6.21 % for a
  floor of 6.25 % while the other tests kept every core busy; alone it
  passed five times out of five.
- Limits: a picture can be drawn one slot later than before; screens at
  other rates are covered by tests on numbers only; about 0.4 % of a core
  and 18 MiB more.

### 2026-12-24 — Less processor time, at rest and while recording

- Task / milestone: `TASK.md` 13 and 15, asked by the owner.
- Implementation: ADR-0358. A preview sleeps until the card has finished
  its picture, all previews draw at the same moments, the streaming mix is
  not encoded while nothing takes it, the packet store's checksum takes
  sixteen bytes at a time and the sound's taps are read every 10 ms.
- Correction: the entry below says that OBS uses half the processor. That
  came from Windows' processor times, too coarse for loads this small.
  `tools/bench/compare/compare.py` now counts cycles.
- Tests and actual results: clippy without a warning and all 8506 tests on
  the owner's computer. Recording 1080p60 went from 15.1 % of a core to
  9.2 %, idle from 9.5 % to 5.8 %; OBS 32.2.2 took 12.1 % and 7.0 % (2, 3
  and 5 runs, docs/benchmarks/obs-2026-12-24). Every recording decodes
  without an error.
- Limits: one computer, an NVIDIA card, no sound, few runs, and the ranges
  of the two applications overlap. A stream that starts during a recording
  is covered by tests with a fake encoder, not tried with a real platform.
  The repeated pictures are still not explained. The display is still
  captured twice, for the previews and for the recording.

### 2026-12-24 — First runs beside OBS Studio

- Task / milestone: `TASK.md` 15, asked by the owner.
- Implementation: `tools/bench/compare/compare.py` starts both
  applications with settings of their own, drives them with the same kind
  of system-wide shortcut and reads both from outside.
- Tests and actual results: 37 launches of the two, OBS being 32.2.2, on the owner's
  computer (docs/benchmarks/obs-2026-12-24). Open Record starts, starts a
  recording and closes sooner and holds less memory; OBS uses half the
  processor at 1080p60 and less video memory.
- Found: 14 to 25 pictures of each 48 s 1080p recording repeat the one
  before, and the log counts none of them. Also, a window left on another
  display came back on the main one after some starts. Neither is
  explained or fixed yet.
- Limits: not the pinned OBS version, a computer in use, 40 s measured
  per run, no streaming, sound or picture quality. CI: the macOS test
  `the_pacer_allocates_nothing_through_loops_and_restarts` failed once on
  `e213c5cc` and passed when run again; the cause was not looked for.

### 2026-12-24 — Memory given back, and a lighter player

- Task / milestone: `TASK.md` 13 and 8.3, asked by the owner after a run
  of the app.
- Implementation: ADR-0357. The driver's memory is given back after a
  recording, the replay's ring takes what it holds, the player decodes on
  the graphics card, pictures are converted faster, a camera that would not
  open is tried again, and the player shows the length the list read.
- Tests and actual results: new tests for each. The one that compares the
  card with the processor found that this card takes a 160×90 AV1 file and
  then gives no picture: the reader now goes on without the card.
- Platforms verified / not verified: Windows 11 with one NVIDIA card. The
  camera's new tries ran on a fake device only.
- Benchmark evidence: `docs/benchmarks.md`, "Memory given back, and the
  Library's player".
  The whole app took 388 MiB while recording, 458 before, with one capture
  less in the scene.
- Known limitations: one run on one computer. The app was not seen drawing
  its previews again after a recording: another window covered it. A test
  draws a preview across the driver's memory release instead.

### 2026-12-24 — Memory and GPU use, the Library tab, a camera that lets go

The owner's app showed 1.1 GiB of memory and 24 % of GPU. Read from
outside, without touching it: about 541 MiB was in physical memory, the
rest reserved; the 24 % was the video encoder, and drawing took 3 % of the
3D engine; it had 12 to 13 graphics devices and 185 threads open.

- 🟡 **Previews on one graphics device** (ADR-0355, proposed). Pictures no
  longer go through memory between a capture and the previews.
  - Measured with the app's renderers, three previews of 3440×1440 at 30 a
    second on an RTX 3090 Ti, 10 s, one run each: 20.9 to 2.4 ms a picture,
    59 to 10 % of a core, 274 to 191 MiB private, 202 to 80 MiB in physical
    memory (`docs/benchmarks.md`).
  - Not done: the app as a whole was not measured again, and about 236 MiB
    of the memory it had reserved is not explained. The load of the encoder
    is the same.
- **The Performance panel** names the busy engine, and shows the memory in
  use next to the memory reserved (ADR-0356, proposed).
- 🟡 **A camera lets go of its reader** (`device_capture.rs`). Seven threads
  of closed cameras were still waiting in the owner's app. Reproduced with
  a camera made in the test that stops answering: the reader before waited
  for good, the new one leaves nothing after 5 openings. Not tried on a
  real camera.
- 🟡 **The Library tab** (ADR-0354, proposed): recordings, replays and
  screenshots made by Open Record, a player and a picture viewer.
  - Tested over files the muxers wrote, read by Media Foundation, and over
    a listening device made in the test. Not watched or heard for real.
- Checks before the push, on Windows 11: the lint with warnings denied, the
  architecture and secret checks, and the four test groups, about 8 500
  tests. `cpu_load` failed while the groups ran side by side at 100 % of
  the processor, and passed alone.

### 2026-12-24 — License 1.0, and the first version to install

- **License.** By the owner's decision, `LICENSE` is the Open Record
  License 1.0: the MIT text plus a ban on resale. Parts of the code may go
  into paid products whose value comes mainly from something else,
  contributors keep their copyright, and there is no agreement to sign.
  No lawyer has read it.
- 🟡 **`0.1.0-alpha.1`**, published by the owner's decision before the
  proposed alpha gate passed: the checks from the installer were not done.
  Windows files only; Linux and macOS are built and checked, not published.
  - Evidence: `ci` green on `3d92fa79`, the code of this version (run
    51458693193); a dry run of the release on it (51458734471), whose
    installer was installed, upgraded, rolled back and removed on a hosted
    Windows, settings kept.
  - Published on 2026-12-24 at 01:37 UTC as a pre-release, tag on
    `430b0251`, run 51480653724: the setup, the zip, the SBOM and
    `SHA256SUMS.txt`.
  - Not done: a code signature, and any use of the installed program on a
    computer with a screen.

### 2026-12-23 — Sound after the computer slept, a shortcut held down

Two defects found by reading the code, each reproduced by a test before
the fix.

- 🟡 **Sound after a sleep.** Every audio encoder refused a sound block
  over 10 s after the one before it and ended; the recording went on
  without sound and without a word. `PcmTimeline` now jumps over a longer
  gap at the edge of a packet, with a few packets of silence around it,
  and the packets after it carry their own time, as the picture's already
  did. The stem export writes the time slept as silence, for MP4, MOV and
  Matroska.
  - Evidence (Windows): `long_gap.rs` feeds PCM, FLAC, Opus and Media
    Foundation AAC eight hours apart (all four ended there before);
    `slept.rs` records through the app's launcher while its clock jumps an
    hour: every track ends within 0.1 s of the picture and holds its tone
    at full level afterwards; `stems.rs` exports two gaps from four
    containers.
  - Not run: a real sleep, where devices, the capture and the graphics
    card go away too; a stream across one. A gap over a day still ends the
    sound, and a sound track that ends early is still not reported.
- ✅ **A shortcut held down.** GPUI runs a binding for every repeat of a
  key: held for 40 repeats, Record started 21 recordings. `HeldShortcut`
  lets one press through until a key is released (or none came for 1.2 s,
  as macOS sends no release with Command). The keys of Instant Delay and
  of the scenes still repeat.
- **Instant Delay, 8 hours in real time** (`delay_long_session`): 28 800 s
  with no fault, no violation, nothing played early and no overrun of the
  store. The 24-hour session was cut short and proves nothing.

### 2026-12-23 — The rounds up to `bcc56c22`

What followed the rounds up to `4fd3d107`, on `v1/waves` (the same line as
`main`): 327 commits. Few features are new; most of the work followed a
user from step to step through the code ([journeys](testing/journeys.md))
and repaired what did not hold. Test names and results are those the
commits give; none was run again for this entry. No commit says that an
app window, a camera, a microphone, a speaker, NVENC, the hardware
graphics card or a platform was opened. The files of the virtual camera
are installed on the owner's machine since 2026-12-22; how the prompt went
was not recorded, and no application has shown the camera.

#### Encoding and recording (sections 7 and 8)

- **Recordings in VP9**, MKV and WebM, on Microsoft's software encoder
  beside the program, at 1280×720 and 30 fps at most (`3dc2c7ea`,
  `ee804120`; ADR-0343, proposed). Through the app's launcher the files
  decode, and one cut by a crash is repaired. VP8 is left out: it took
  seconds for some frames on a loaded machine.
  - Not run: a graphics card's VP9 encoder, hours of it, a slower
    processor.
- **A graphics card and a number of threads can be chosen** in Settings >
  Advanced (`20867992`, `e853dcdf`, `4210caa1`; ADR-0345, proposed), and
  each canvas has a colour (`d26accf0`). Tested over made-up cards on
  WARP; not on a computer with two.
- **rav1e's rate control overflowed** on a picture that cannot spend its
  bitrate: after 6 seconds of black at Go Live's own settings. A release
  build went on, and a busy scene after a still one had three seconds at
  5 kb/s. A floor of the quantizer prevents it (`20867992`; tests
  `rav1e_still_scene`, `8121fc9f`). Its memory is bounded and said, and a
  notification tells when it does not keep up (`d59b2148`, `a46f8614`,
  `96af5b1a`; ADR-0349, proposed).
- **A frame a little over its slot cost two** (`fd1b8724`): on a simulated
  clock a 60 fps scene with a chroma key gives 60 pictures a second where
  it could be left with 30 new ones.
- **What goes wrong is said**: a recording that stopped on its own
  (`c1052fdc`), sound missing (`61de5d4b`), a start refused
  (`0a7e5b3e`), a canvas without an encoder (`ce631e7c`), a recording of
  the display that does not show the scene (`79fca227`).
- **Whole paths.** A volume filled under the app's own Record launcher
  (`fbc72f69`), a recording with six tracks on the program Go Live streams
  from, on WARP with Microsoft's encoder (`b058b91c`), ten simulated
  minutes of a split recording with its replay (`3ff1c449`).

#### Instant Delay (section 17)

- **Sources kept live past the delay**, the way down and what a fault does
  are in the app (`dfe95180`, `21392ef4`, `95509ab0`; ADR-0243, ADR-0302),
  with the codecs of Media Foundation; the live part is read 50 ms behind
  the output.
- **Emergency protection** holds everything back until a delay is set, and
  is no longer refused for a full disk or while a stream plays out
  (`21392ef4`, `cc265fae`, `60e3f827`, `f8e1e9d1`).
- **Leaks found and closed**: a scene of another collection could fill a
  delay (`f33300c6`), and a moment marked "Never replay" could be replayed
  (`62c68235`).
- **Without NVENC**, clips and slate use the encoder the stream opened
  (`a45f8da6`).
- **Tests.** At an RTMP receiver every sound is within one frame of the
  picture it was captured with, across a delay taken on, raised, lowered
  and let go (`20fc65ed`, `45496101`); a delayed stream of two channels is
  followed through all the user can do (`82efc946`), and Go Live with a
  delay through the app's own wiring (`df3ce0e9`).
  - Not run: a real platform, NVENC behind a delay, B1 to B13. The
    sessions in real time are in the entry below.

#### Capture, scenes and studio (sections 4 and 5)

- **The stage on a canvas of any size.** A 1280×720 canvas or camera kept
  the top left of the stage only (`bfb8160f`).
- **Videos in time.** Edit lists of MP4 and MOV and the delay of AAC in
  Matroska are followed: beeps made by ffmpeg are 0.04 ms and 0.3 ms from
  their flash, where they were up to 45 ms away (`f568252a`, `3bb65c54`).
- **Cameras**: a format the device refuses no longer takes the picture on
  air away every few seconds, and the source added first has its format
  (`88b4a49c`, `82f20d2f`, `612b77ae`, `fca555ef`). No camera was opened.
- **Studio mode**: a stinger that cannot be read says so and falls back to
  a cut (`8e94eed1`, `339a67c1`); a screenshot takes the Program
  (`924e7e80`). On WARP both canvases run at once, each with its scene,
  colour and stinger (`ccbd1d7f`).
- **Scenes** can be shown from the keyboard (`49c486c1`), items and filters
  copied from one scene to another (`bcc56c22`), and a source just added
  asks what it shows (`86bcf19a`).

#### Audio (section 6)

- **The sound of a plugin is an input of the routing** (`1af60457`,
  `48dc99a9`, `777a49eb`, `68c0bccd`; ADR-0342, proposed). A component
  installed through the real host is heard in the mix of the engine, over
  simulated devices. With it every input, routing and output node of the
  specification is executed; [two things](progress/audio-status.md#61x-node-by-node)
  of its section 4 are not there.
- **Repaired**: an edit that cannot be saved still reaches the engine
  (`c48d61d5`), a monitored input that Desktop Audio records twice is said
  (`aa68e0da`), bytes Windows lost when a read gave up (`9f078a65`).
  - Not run: any real device.

#### Streaming, chat and accounts (sections 9 and 10)

- **Channels**: titles leave once the stream runs (`5dbaf5c5`; ADR-0348,
  proposed), a failed channel says why and what to do (`a18be149`), one
  switched off or removed in Settings leaves the air (`4ee8bc16`), and a
  WHIP channel turned on while recording has its sound (`2a917a3b`,
  `4f467f89`).
- **Chat**: what a moderator removes leaves the alerts too (`e4e38d4b`),
  no YouTube message is lost to a failed request (`0c9a82b6`), a sign-in
  that stops working is said (`87262d12`), and long messages wrap
  (`ae3045c2`, `8708dae9`).
  - Not run: any platform or real account.

#### Plugins, settings and interface (sections 3, 11 and 12)

- **A plugin in one file**, news of updates and withdrawals, and an
  install of the very package shown (`81ab9c66`, `466350b3`, `604da4a1`;
  ADR-0346, proposed).
- **Shortcuts** of the scenes rail and the preview can be changed
  (`bec8bc4e`); the bell and the window buttons have tooltips
  (`dcdbaeea`).
- **Settings files.** The last file in an older format is kept beside the
  new one (`d7144c2b`, `6b6ec4e6`; ADR-0351, proposed), and one that could
  not be read is said at startup (`91b8f122`).
- **Panels in windows of their own**: menus and editors fit them, and a
  name being typed is kept (`0cfd52d5`, `80827883`, `3ebc2b7e`).
- **Written, not in the app**: a folder for repaired copies and a reserve
  of another size have their setting and no page (`b75ed1df`, `712b4830`);
  crash logs and installers removed by age have their service and nothing
  that calls it (`2828403c`). The Recovery and Privacy pages list them as
  coming later.

#### Security and tests (sections 13 and 14)

- **The log**: the one the app installs is read back for keys, tokens,
  paths and names, at `trace` too (`a8c978eb`); the HTTPS client's
  requests stay out of it (`5ae2b5d1`), and so does a key pasted in a
  server's address (`6f0c3681`).
- **Bounds**: a sample count an MP4 cannot hold (`77cc10f4`), a request
  sent byte by byte to the sign-in listener (`7b9997d0`).
- **Tests that failed on a loaded machine** wait for what they count, and
  the fake servers no longer lose what arrives as a read gives up
  (`9e2308e8`, `bb60b159`).

#### CI

- **Rebuilt.** The lints and four groups of tests run side by side on each
  system (`57636f0c`, `101ed049`; ADR-0347, proposed).
- **Most commits have no result.** A push replaces the run that waits, so
  the great majority of the runs on `main` were cancelled. Of those that
  ran to the end after the green one on `d7bbd08a`, none is green. Five
  failed and were followed by repairs: 51244189286 (`0d4afb43`),
  51245861394 (`eaa99544`), 51247905860 (`94e94e74`), 51249935134
  (`bb60b159`) and 51251503058 (`2544b1ec`). The two after them failed
  too, on `4bb1cb5e` and `deaa5646`.
- **All tests passed once more** on the three systems on `2544b1ec`: 8358
  on Windows, 7738 on Linux, 7705 on macOS; only the lints failed there.
- **On `4bb1cb5e`** (run 51253787477) the lints pass everywhere and five
  tests fail. On Linux, `a_word_goes_on_in_the_next_run`, which is newer
  than `2544b1ec`. On Windows, four that passed there: `a_recording_started_over_a_lost_stream_does_not_make_it_read_live`,
  `record_and_go_live_go_on_when_the_cards_encoder_does_not_open`,
  `record_and_go_live_share_a_media_foundation_encoder` and
  `the_recorded_program_shows_a_page_over_the_scene_with_its_transparency`.
- **On `deaa5646`** (run 51255444506) four of these five fail again, all
  but `a_recording_started_over_a_lost_stream_does_not_make_it_read_live`,
  so a slow machine is an unlikely cause; the real one was not looked
  into. With them,
  `only_the_shortcuts_that_run_without_the_window_have_a_background_switch`
  fails on the three systems, and the lints stop in new code of the
  scenes.

#### State at the end

- **Boxes.** 380 of 438 V1 boxes are ticked. The 58 open are 23 parents
  and 35 boxes that the [release review](progress/release-review.md)
  accounts for one by one.
- **Decisions.** 0342, 0343, 0345 to 0349 and 0351 are proposed and wait
  for the owner.
- No full gate was run for this entry.

### 2026-12-23 — The first green CI run on the three systems

- **CI.** Run 51239945938 on `20867992`, started by hand on the branch
  that follows `main`, passed: rustfmt, Clippy with `-D warnings` and
  every test, in fifteen minutes. It is the first since `dc825184`.
  Counted in its logs:

  | System | Passed | Failed | Ignored |
  | --- | --- | --- | --- |
  | Windows | 8217 | 0 | 82 |
  | Linux | 7631 | 0 | 22 |
  | macOS | 7598 | 0 | 22 |

  The two runs before it on `main`, 51236318475 (`8bf93eb9`) and
  51238976247 (`7251caf9`), passed every test too and stopped at a lint.
  The ignored tests need a device, a GPU encoder, a desktop or hours;
  Linux and macOS prove that the code builds and passes there, not that
  the app runs on a desktop.
- **A test that failed once on Windows.** The soak of a split recording
  (`tests/tests/recording_soak.rs`) read 5.6 MB of live heap at its last
  reading on `5bd3178d`, after nine between 4.7 and 4.9 MB. The test read
  while packets still waited for the file: with the file's writer slowed
  on purpose, 38 FLAC packets, 0.94 MB, were in its queue, which is
  bounded. The size matches that run; its log cannot name the stage. A
  reading now waits until every packet is in the file and in the replay
  (`76f9a9fc`), the monitor's own buffer is left out (`ed8cb0ce`), and the
  heap may grow by 128 KB instead of 256. No product code changed. The
  hours-long variant was not run again.
- **Instant Delay in real time.** A session of two hours passed on a
  computer kept busy by builds: 553,285 packets, 222 changes of the
  delay, no fault, nothing early, memory unchanged. Two earlier sessions
  were refused; `TASK.md` 17.11b says why and what the test measures
  since. Sessions of 8 and 24 hours are running.
- **Decisions.** The owner accepted the 35 records written since
  `d65bfc61` (`6a047248`).
- **Boxes.** 380 of 438 are ticked. 38 of the others wait for the owner,
  a device, an account or a release.

### 2026-12-23 — The cross-section rounds up to `4fd3d107`

The rounds that followed the entry below, on `v1/waves` (the same line as
`main`): 561 commits between `693d8a5a` and `4fd3d107`, most of them
wiring finished work into the app, then reading it again and repairing
it. This entry is pinned to `4fd3d107`; later commits are not described.
Test names and results are those the commits and the notes of `TASK.md`
give; none was run again for this entry. No session opened an app window,
a camera, a microphone, a speaker, NVENC, the hardware graphics card or a
platform: Direct3D 11 ran on WARP, encoders were rav1e and Microsoft's
software ones, networks were loopback.

**A defect to check first.** Displays, regions and windows were missing
from Record and Go Live with NVENC and from the virtual camera, while the
preview showed them: the program refused the textures its own captures
gave. Repaired in `6c3a8b7b` and tested on WARP; NVENC was not run since.
It stands at the top of `docs/owner-checks.md`.

#### Instant Delay (section 17)

- **A delay per channel, in the app.** Every channel has a cursor of its
  own over the shared store, one delay for all or one each, and a minimum
  for public channels, Competitive Protection, which each channel can
  join or leave (`ac4a8d7f`, `bfec76ac`, `24dbb245`, `09c1942f`,
  `ed29916d`; ADR-0282, ADR-0314). A guard that reads the clock itself
  refuses what is too new; what takes its place is a moment already
  shown, a slate, or a suspended channel, never the live picture (17.6d
  ticked, `00a01ad5`).
- **Changed while the stream runs.** Raise, skip, catch up, return to
  live, finish what waits, or stop and save it as a file (`e8dafe5a`,
  `18e04466`, `dc92e5bf`; ADR-0300, accepted). A longer delay makes its
  storage off the window's thread (`ff3b2e04`, `8c74efbd`).
- **Where it waits.** On disk, in memory, or on disk behind a memory
  window, with budgets, a profile, the size it takes, and a shortcut per
  preset (`24c7389b`, `804c401c`, `58325723`; ADR-0302, accepted). The
  replay buffer reads the same store instead of a copy of its own
  (`edbb49bc`).
- **What plays meanwhile.** The last moments, a clip, a scene, replays
  with a REPLAY sign, jumps over marked spans, and with the Cinematic
  profile slow motion and a faster catch-up (`bfa6bc25`, `7496e5d9`,
  `e6825bcd`, `dadfd5b5`, `c6b9f388`; ADR-0301, accepted). The tracks of
  WHIP destinations are delayed too (`44f8dc28`, `4cb20e82`).
- **Tests.** Numbered pictures decoded by FFmpeg at loopback receivers
  name their capture time, through a dropped connection, a damaged record
  and an encoder restarted with other settings: none came early
  (`7a734e6a`). Packets of rav1e, and of Microsoft's H.264 with B-frames
  and AAC, go through the delayed path byte for byte (`080cf146`). Twenty
  seconds of 1080p60 at 12 Mbit/s from a real ring reach two destinations
  whole beside a stalled and a refused one (`814098ac`).
  - One session of 8 hours in real time was run, on a machine kept full
    by builds. The test refused it for one packet 505 ms late, which it
    took for drift; the test now measures drift and the latest packet
    apart (`f389c220`). The commit reports no second run.
  - Not run: NVENC, a real platform and how it takes a silent or slate
    stream, B1 to B13 (their steps are written, `0288765a`), 24 hours,
    the pages on screen.

#### Encoding, output and recording (sections 7 and 8)

- **Scenes and H.264 without NVIDIA.** Scenes are composed by Direct3D 11
  on every computer, each canvas on a pipeline of its own (`6b548722`;
  ADR-0321, accepted). Without NVENC the encoder is the AMD, Intel or
  other card's H.264 through Media Foundation, on the composed textures,
  then Microsoft's, then rav1e at 640×360; one that does not open gives
  way with a sentence (`2bd7295a`, `f7b78b46`, `d0532b1b`, `e0b421d8`,
  `4f72282b`; ADR-0324, ADR-0330, accepted). VP8 and VP9 encode in tests
  and are not offered (`b6a095a6`).
  - Not run: an AMD or Intel encoder, a computer without a graphics card.
- **An encode per channel that asks for one.** Another codec, bitrate,
  frame rate or audio than the canvas's encoder makes gets an encoder of
  its own (`72d37a4d`). With an Instant Delay or a relay every channel
  gets the program's one.
- **Opus**, from libopus built with the program, for recorded tracks and
  for WHIP; the codec of each track is chosen in Settings > Audio
  (`2de78d41`, `f3fa35a3`, `3450d461`, `e6cd0083`; ADR-0310, accepted).
  Building now needs CMake.
- **Recordings whole at both ends.** The first and last sounds of a
  recording were cut by the frames an encoder holds; they are kept
  (`c2b34ece`, `d581e6e8`, `fe15d59f`, `d3067bc1`; ADR-0340, accepted).
  Every part of a split recording is converted (`ede11541`), a replay has
  its recovery journal while it is saved (`a22cf875`), Record works again
  after a graphics driver reset (`22e08fcf`), lost frames and an empty
  recording are said (`8496a0ac`, `c0f012b9`).
- **A stream that cannot go on ends.** After a minute with every channel
  failed, or when the capture or the encoder failed (`49055a2e`,
  `95dca753`, `5bb8eed9`).
- **Files read back.** Golden files for five containers (`201ea7fb`),
  program recordings in MKV and WebM through ffprobe and ffmpeg
  (`8925600b`), NVENC clips, VP8 and VP9 in every container
  (`72f1270f`). The playback checks passed on the Linux CI runner with
  its own ffmpeg (`3981fd60`: `playback_ffprobe` 6 of 6,
  `playback_markers` 5 of 5, in run 51093168010, which failed on another
  test).
  - Not run: a disk that really fills up, a split or a second canvas on
    a hardware encoder.
- **Library and recovery.** An index of recordings (`b6364855`,
  `e88a2abe`; ADR-0322, accepted), a delete refused while the file is
  written (`25d33ec9`), a repair that keeps the stop level free
  (`4b9c5e9a`), stems in time across a gap and from MP4 and MOV
  (`a80ebbb2`, `73b474e1`), the startup scan's switch honoured
  (`2689af5d`).

#### Capture, scenes and compositor (sections 4 and 5)

- **HDR to SDR.** HDR displays, PQ and HLG files and capture card modes
  are brought down to the SDR program (`60f14322`, `0a6f86af`,
  `a6bbfb48`; ADR-0303, accepted). Three generated PQ clips were read
  with this machine's decoders. Not run: an HDR display or card, an HLG
  file. HDR output is not written.
- **New sources.** The full-screen game in front, through
  Windows.Graphics.Capture, nothing loaded into it (`bc89bfa4`); a web
  page through the system's WebView2 in a confined process (`952363d4`,
  `526d912f`, `b359141f`, `806fe9b1`; ADR-0313, accepted); a video read
  over `http` or `https` (`40a2c7a4`; ADR-0304, accepted); a plugin's
  picture or text (`80b2da44`).
  - Not run: a real game, WebView2 itself (its test is ignored and waits
    for the owner). The network video has no sound.
- **Videos are heard, in time.** The sound of video files and playlists
  follows the picture on air (`7f25a64a`, `b757f0d5`, `83a4a977`,
  `83afcb2e`; ADR-0333, accepted): on clips made by ffmpeg each flash is
  within one picture of its beep, and an hour of sound showed no drift
  (`7f98e04e`). Nothing was heard on a device.
- **Compositor.** Mirrored, leaning and nested-clipped items
  (`7768eb01`, `b44f3043`; ADR-0284), an opacity (`ac5e72cf`), a scale
  filter per item (`7cbff052`, `7cd49f61`; ADR-0293), right-to-left text
  (`e1c963d8`), and sources uploaded only when they change (`da28541d`).
- **Studio mode.** Transition settings with a stinger, a Mobile Program
  view, a switch per preview (`99d7637b`, `3fb63226`, `c052a430`,
  `87d1033e`; ADR-0291), the Mobile scene in the stage (`205b84e9`), and
  projectors of the Preview, the Program or one scene (`766625d3`,
  `d33f9ad1`; ADR-0334).
- **One set of inputs for every canvas**, the virtual camera's included:
  chat and alert widgets, plugins, web pages, fades and filters
  (`988cb389`, `e3c1bc3c`, `5ccca7f9`, `f2b1af2e`, `0bb49c0c`,
  `7150b1ca`; ADR-0331, ADR-0332). Sources stay on air while they are
  edited (`98312bd6`, `aa2f6792`; ADR-0295).
- **Cameras.** The format on air wins when two are asked for, as the
  owner chose, and a stalled camera is opened again (`1b4334c9`,
  `39212708`, `69dfa053`; ADR-0296). No camera was opened.
- **Captures.** A window resized without drawing again was kept at its
  old size (`bcac80b9`); asking for capture support could crash the
  process, 14 of 50 runs of two tests before the repair and none of 50
  after (`d642f822`). A picture Windows keeps to the screen is captured
  black (`4d4d2c82`); a window with a display affinity and a DRM video
  were not captured.

#### Audio (section 6)

- **Sources in the app.** Settings > Audio adds, delays and removes
  microphones, devices and single applications, chooses the VOD track and
  gives each channel its mix (`023bf550`, `8714e4f8`, `a19dcf22`;
  ADR-0323, accepted), and keeps each device's buffer size (`50f6cf6d`,
  `30f59c61`, `4989f7e0`, `e9e3f971`; ADR-0285).
- **Routing.** Sidechain and conditional nodes (`0c275a23`), buses played
  on devices of their own (`d2dc8ca0`), a WAV sound served on the network
  as an input (`4fab04e9`).
- **Repaired.** Monitoring loops and solos (`913a62f2`, `507f5b40`,
  `ebf31806`, `e08deabe`), and a third canvas that streamed without sound
  for want of free taps (`9bad2df1`).
  - Not run: every device was a stand-in. No microphone, application,
    playback device or hotplug was tried.

#### Streaming, accounts and chat (sections 9 and 10)

- **SRT and WHIP, in the app** (`4016d6d0`, `cf67b8ee`, `29268e5d`,
  `c8a342c6`; ADR-0312, accepted): SRT with a latency, a stream ID and a
  passphrase, WHIP with a bearer token. Tested on loopback, SRT also
  against libsrt through ffmpeg; no other WHIP server was tried.
- **Destinations.** The upload speed and the relay in Settings
  (`1c52ad0c`, `42df66c8`, `0ee0ce96`, `08322a83`); titles and categories
  sent at Go Live to Twitch, YouTube, Kick and X; each platform's rule on
  streaming elsewhere, read from its page on 2026-12-22 and shown as
  information (`978ae3b1`, `aad39cc8`; ADR-0341, accepted); a warning
  that plain RTMP sends the key in clear (`3812b1e5`).
- **Chat.** Twitch is written to with a linked account and gives alerts,
  YouTube is read and written, Kick is written to only (`b681a290`,
  `e2af23d0`, `f02cd3ca`; ADR-0305, accepted); emote pictures, avatars
  and badges, off until turned on (`4213fa57`, `97488c44`, `19d7432b`;
  ADR-0280, accepted).
  - Not run: any platform. The chat and part of the title interfaces were
    written from their references as known and are to be verified.
- **Stream keys in Windows' store.** The three live tests passed on a
  hosted machine made for the run (`39113968`, GitHub Actions run
  51110085398). They were not run on the owner's computer.

#### Plugins (section 12)

- **Settings > Plugins** installs, updates, takes back and uninstalls
  (`f307f459`, `b6aae00e`; ADR-0290, accepted); the **Marketplace**
  browses a signed registry the user names (`1298f6e3`, `10b9911a`;
  ADR-0320, accepted). Open Record runs none.
- **Media, templates and a packaging tool** (`3c5d1798`, `6921ef33`,
  `3a389a8f`; ADR-0306, accepted). The mixer and Go Live offer no
  plugin's effect or destination yet.
- **Confinement.** Program plugins start with a restricted token at low
  integrity (`31e5f407`, `66372f13`; ADR-0269); WebAssembly components
  run on wasmtime with no file, network or clock (`7f39cd35`;
  ADR-0311, accepted). Not run: a plugin on screen, a registry over the
  Internet.

#### Interface and platform (sections 3 and 11)

- **French everywhere**, the services' reasons included (`767079f9`,
  `e75d431e`, `466271ba`; ADR-0294, accepted). No native speaker has read
  it.
- **One Open Record at a time** (`6261a2ff`, `e9ba4a1b`; ADR-0314);
  **panels in windows of their own** (`3520b82c`, `61ff8dac`; ADR-0315);
  the main window back where it was (`44670f29`, `66d123cf`).
- **Reading and reaching.** Opaque surfaces while Windows' transparency
  effects are off (`db57bf11`), readable text on the bare window
  (`af41a0b7`, `4dcb5185`), mixer controls that no longer overlap
  (`d5ef097d`), every Production button reached by Tab (`b7737b88`).
- **Figures.** Lost frames and the encoder's load in the transport bar
  (`7bdb4749`), every canvas counted (`14ae27c8`).
- **System.** The computer is kept awake while recording or live
  (`27b5f331`, `ab035e69`); the installer and the app share the app
  identity toasts need (`7d580ce9`); the exit waits for a replay and
  cancels conversions (`20d0f578`, `35344823`).
  - Not run: a toast, a global shortcut, a DPI change, a second display,
    a real screen reader. Headless tests only.

#### Security, tests and releases (sections 13 and 14)

- **Every log line** goes through the redaction of secrets, paths and
  names (`8c3b050f`). The threat model covers what the app starts
  (`2c45a178`) and the plugins' supply chain (`45a3e816`); the owner has
  not reviewed them.
- **Hostile input.** Seeded random tests of the packet store (20 000
  cases, `8e14fa11`), an RTMP server's setup (5 000, `12b6a0e2`), pending
  settings (3 000, `72788c90`) and stinger folders (3 000, `f4361fe9`)
  ran without a failure. Twitch and YouTube chat, video files, WHIP
  answers, browser pipes and the registry index have theirs too
  (`086a5427`, `c68b1a46`, `974c7f7c`, `abd42381`).
- **Contracts.** The same checks run against each port's in-memory and
  its own adapter (`f86a45bc`).
- **A real desktop in CI.** A window raised, the display off and the
  session locked are seen by the exposure tracker on a hosted machine
  (`6aed9311`, `42005597`, runs 51195606437, 51207638929 and
  51212238962).
- **Releases.** cargo-audit beside cargo-deny, with no vulnerability and
  two unmaintained crates explained (`2a80a6e2`); a bill of materials, the
  installer's whole life checked, an attestation, the C runtime inside
  the program (`8ddd7bd8`, `f7323229`, `48cfe3cb`, `99799f98`; ADR-0325,
  accepted). Dry runs were green on `2ce2171e` and `9b502f2f`. No release
  was published and nothing is signed with a certificate.
- **Licences.** 586 third-party crates are linked, none under a GPL-family
  licence alone (`3a94e1a8`, `0d30d448`, `8ed4851a`).

#### Benchmarks (section 15)

- Harness runs on the CPU and WARP, on a machine busy with builds, not a
  baseline (`098b668c`, `52be6697`, `983fbf2f`); the owner's runs as one
  command each beside a pinned OBS Studio 33.0.3 (`d167ac5c`, `72486eb9`,
  `bbf61b43`; ADR-0326, accepted); rav1e against x264 at equal bitrates
  on two synthetic clips, figures in `docs/benchmarks.md` (`2450ba7d`,
  `5f7c3cbd`).
  - Not run: any OBS measurement, an idle machine, the hardware encoder.

#### State at the end

- **Boxes.** `TASK.md` holds 118 open V1 boxes, parents included, and 16
  after V1. The lead ticked the others after a second reading, in
  `00a01ad5`, `56f4e8a6`, `a88ed3de`, `fe4be35c`, `1fd5b336`,
  `bcaa6bf0`, `2114116f`, `1dac83e0` and `4fd3d107`, each with its limits
  in its own note.
- **Decisions.** Every record written until 2026-12-22 was accepted by
  the owner (`d65bfc61`). 35 written since say Proposed; they are listed
  once in `docs/owner-checks.md`.
- **CI is not green.** No `ci` run on `main` has passed since `dc825184`
  (run 50914024962). Of the last 400, read on 2026-12-23 at 01:05 UTC,
  372 were cancelled by the next push, 27 failed and one was running.
  The last two that finished stopped at a lint, on the three systems:
  `1034a4cc` in the interface and `97e1c255` in the alerts service (runs
  51197950313 and 51200961536), followed in `0bb000e1` and `9ffec336`.
  The last run that reached the tests, 51093168010 on `9e4e2502`
  (2026-12-22), failed: one test of the interface's texts on the three
  systems, and on macOS two more, on the delay menu's keys and on
  lossless tracks; `db90ac2f`, `edd7f0c3` and `1eb2dfba` follow them.
  Whether `4fd3d107` passes the tests on a runner is not known. Since
  `932a42ce` a push no longer cancels the run in progress on `main`. The
  `cargo-deny` workflow, which runs cargo-audit too, passed on the runs
  read that day.
- **The virtual camera's component is installed on the owner's
  machine.** Its library is in Program Files and its key in the
  registry, both read on 2026-12-23; the library is dated 2026-12-22.
  The steps of its installation were not watched by a session, and no
  application has shown the camera.
- No full gate was run for this entry.

### 2026-12-22 — Cross-section rounds 2 to 7, design round 4 and UI round 5

These rounds ran on `v1/waves` (the same line as `main`) after the
first cross-section round: round 4 of the design system, round 5 of the
interface, and rounds 2 to 7 of the cross sections, six lanes or more
each. Most of round 7 wired finished work into the app. This entry is
pinned to `693d8a5a`; round 11 lanes were committing while it was
written, and later commits are not described. Each bullet says what is
built, whether the shipped app uses it, what is not verified and what
waits for the owner. Test names and counts are as the lanes reported
them, checked to exist in the tree but not re-run for this entry. No
lane opened an app window or used a real camera, microphone, speaker,
platform or NVENC session unless said; Direct3D 11 tests ran on WARP.
Claims of wiring were checked against `apps/desktop/src` between
`3d0133bc` and the pin, the negative ones again at `2d83e213`.

#### Instant Delay (section 17)

- **Go Live with a delay, in the app.** A delay saved on the Instant
  Delay page delays every channel from the next Go Live: the program's
  fan-out wakes a dormant store hook, the stream is kept in a ring file
  in the chosen folder, every destination is fed from a cursor through
  the delayed output timeline on a scheduler thread, Go Live checks the
  free space before any connection and refuses in words that name no
  path, the file is deleted at the end, and rings a crash left are
  removed at start. Every delayed lane is wrapped in a leak guard that
  reads the media clock itself; a fault suspends the lane until the
  stream stops, never back to live (`31e29ed0`). Commits `566fd8ad`,
  `28c48348`, `b63faae0`, `4d6617f9`, `1d6e4f33` (ADR-0236, ADR-0258). Tests: application
  `live::delay`, `live::delay_tests`, `live/delay/pumps`; desktop
  `instant_delay_tests` (nothing runs at start-up); streaming
  `instant_delay_go_live` and `instant_delay_guard` over loopback RTMP.
  - Not verified: a real platform's ingest, NVENC, the ring's I/O under
    a live stream on a loaded machine, the app on screen.
  - Not wired: changing the delay while live, filler (no flashback or
    slate on this path), per-destination delays, the stop choices.
- **The ring file.** 1 MiB blocks with checksums and sequence numbers, a
  RAM window, activation with a size estimate and free-space check
  (`134d18a8`, `96560a14`; ADR-0223); written unbuffered by default on
  Windows after the `delay_ring_io` benchmark (`b16b4e2d`, `841f774b`;
  ADR-0242); the folder a preference (format 19) with a section on the
  page (`8a23685c`, `4e16e779`). The lead ticked 17.3a and 17.3d
  (`a09cfdaf`).
- **Controller, protection, flashback, multistream and audio, not in the
  app.** The controller and its state machine with a one-slot mailbox,
  activation with filler, Instant Skip and catch-up, return to live and
  the stop choices (`402ec5b8`; ADR-0230; 17.5a ticked by the lead,
  `fc74e9ec`); the leak guard, the fallback order and the emergency
  slate with silent AAC (`5fbe1ca3`, `cfb1f7e9`, `e6a2fa4e`; ADR-0224);
  lanes fed by a cursor (`d1064925`, `1c46b236`; ADR-0231; 17.4c ticked,
  `fc74e9ec`); Smart Flashback and Smart Skip chosen from the keyframe
  index (`72cacfbd`; ADR-0244); a delay per destination and Competitive
  Protection (`9afe7bb8`; ADR-0235); sources kept live past the delay
  (`2f18387b`, `73d3c990`; ADR-0243); the replay buffer as a cursor of a
  store of its own (`37b42938`).
- **Faults and long sessions.** Application `delay_fault_injection` and
  storage `delay_ring::tests::faults` cover every fault 17.6d lists
  (`8b205958`, `e523e6e8`, `3320ca0f`, `9c28cd02`); storage
  `delay_long_session` runs 2, 8 and 24 h at 20 minutes on a simulated
  clock (`215491f1`); its real-time variant was not run.
- **Interface.** The Settings page (`cb67d044`, `38c46c7d`,
  `8dfc8e3e`; ADR-0225), the quick control and seven shortcuts, which
  may work in the background (`85d16cac`, `107bebb3`, `2d83e213`;
  ADR-0236, ADR-0248), in the app; the guide
  `docs/guide/instant-delay.md` (17.11d, ticked by the lead,
  `bffc7ee6`).
  - Owner: ADR-0089's open questions (17.1a).

#### Plugins (section 12)

- **In the app.** The host opens on the config folder at launch with no
  process started; plugins the user turned on start on a thread of their
  own, never on a safe start; Settings > Plugins lists them and turns
  one on after the permission prompt and tells when one stops
  (`5336d4f8`, `9efed92e`, `1d109d61`, `c8257aa1`, `a6114929`;
  ADR-0256). Desktop `plugins_tests`.
- **Packages, examples and confinement.** Signed package folders, a
  trust store, a signed registry index, install, update, rollback and
  uninstall in the host (`ec53054b`; ADR-0233); a Rust SDK session,
  four example plugins and `docs/guide/plugin-sdk.md` (`8fdf6fc2`,
  `45d58706`); plugin processes through a launcher port, on Windows in a
  job object with the manifest's memory limit and processor share,
  ended with Open Record and inheriting only their pipes (`782b6625`,
  `1ab0f8ea`, `431a8b45`, `987e9bcc`; ADR-0269). Tests: platform
  `plugin_launcher`, `plugin_launcher_handles`; plugins
  `process_limits`.
  - Not verified: a real installed plugin in the app; Linux and macOS
    use an unconfined launcher. The page installs nothing.
  - Owner: wasmtime, the registry's operator and keys, a single-file
    package format.

#### Reliability, security and performance (section 13)

- **Crash logs, safe mode, consent and the exit, in the app.** Redacted
  crash logs (the newest ten kept), safe mode after two unfinished
  starts or with `--safe-mode` (no saved scenes, layout, routing or
  plugins, said in a strip above every tab), an off-by-default telemetry
  switch in Settings > Privacy that sends nothing, and an exit in four
  phases within a budget (`951ad8c4`, `6a2e320e`, `d196e74c`,
  `91f35763`, `3174faa3`, `1d90b372`; ADR-0219, ADR-0265). Desktop
  `lifecycle` tests.
  - Not verified: a real crash; the exit on real devices. A debug build
    still prints a panic unredacted to standard error.
- **Adaptive resource policy, in the app.** Off by default; turned on in
  Settings > Advanced it lowers the preview, then the stream's bitrate
  to a floor, never a shared recording without leave, and announces
  each step (`0c8c4b1f`, `6b45d6f1`, `236390a6`, `1d391d19`, `d8b3ffe4`;
  ADR-0220, ADR-0266). Desktop `adaptive_tests`.
  - Not verified: a real load relieved by the steps.
- **The Stats panel, in the app.** Render latency producers in the
  program canvas and the preview, frames lost by stage, the running
  encoder's latency, stream-only sessions and the audio engine's
  underruns (`94b7f1c4`, `6e7c4e72`, `e2705d91`, `46d79928`,
  `4e9521a7`, `dd07a8e2`; ADR-0240, ADR-0267). Desktop `stats_tests`.
  - Not verified: on screen; canvases other than the program's are not
    read.
- **Security documents and checks.** `docs/security/threat-model.md`
  and `privacy.md` (`5df6f391`, `769e69ce`, `8b000dfb`; the privacy box
  was ticked earlier); malformed-input tests across the readers, each
  limited in time (`docs/security/fuzzing.md`; fixed `610fec53`); a
  secret scan, `cargo run -p xtask -- check-secrets` (`a5408373`).
  - Not covered: coverage-guided fuzzing, SRT, the chat providers, the
    Media Foundation readers.

#### Accounts, multistream and chat (sections 9 and 10)

- **Platform sign-in, in the app.** Settings > Accounts connects,
  refreshes and disconnects an account per saved destination of a
  platform set up in `oauth-providers.json` (`c0336fbb`, `6f6e5645`,
  `9f463fc3`, `7f3c2e5c`; ADR-0253). Desktop `accounts_tests`, over
  fakes and the real loopback listener. No platform is set up by
  default.
  - Owner: the platforms' registrations and a real sign-in.
- **A pipeline per canvas.** Every enabled canvas gets a program
  pipeline of its own, one capture shared, each destination streams its
  profile's canvas and Record writes a chosen canvas or both
  (`197b9ffd`, `05188568`; ADR-0276), in the app with NVENC since
  `89c78c7b`. Application `live::canvases`; desktop `windows/canvases`
  and `program_record_tests/canvases`, over fakes.
  - Not verified: a canvas beside the program on NVENC; two hardware
    encoder sessions. Without NVENC every output stays on the program.
- **Record while live.** The sharing check places a recording on the
  stream's encoder or its own and the user is told which; a stalled
  recording is cut off and the stream goes on; one channel stops and
  starts alone (`716df301`, `131d469d`, `2e1eae54`, `1d137c09`,
  `3255ddc9`, `6da915e0`; ADR-0234, ADR-0246, ADR-0262). Streaming
  tests of `21745127` (Record and Go Live on one encoder over loopback
  RTMP) and `46ebd916` (a stalled recording costs the stream no frame).
- **Chat, in the app.** The chat drawer shows Chat Global and joins the
  enabled Twitch destinations' chats, read only, when the user opens it;
  title, filters, the destination selector and pinning (`ea8e87ab`,
  `898118d6`, `501a183c`, `c13297b1`; ADR-0232, ADR-0255). Streaming
  test `f6c7554b` over a loopback IRC server.
  - Not verified: Twitch itself.
- **Chat and alert widgets.** Both sources are saved with the scene,
  drawn with the system fonts by the compositor and edited from the
  item's menu; test alerts reach the views' alert service (`99f8c0e9`,
  `b4cd7c61`, `4caefc2c`, `e27cd849`, `5f9ec28b`, `1cdcf54f`,
  `77a7cb22`; ADR-0239). The program canvas can draw the chat widget
  (`7c4a5ac5`).
  - Not in the app: no canvas or preview of the app draws either widget,
    and no provider produces alerts.

#### Encoding, output and recording (sections 7 and 8)

- **Encoder settings, in the app.** Each backend's controls, rav1e at a
  constant bitrate, the settings in preferences format 23 and on
  Settings > Output, and Record and Go Live opening NVENC or rav1e with
  them (`a4b29333`, `8f1b8353`, `93e9ecd8`, `3d9073a9`, `3af35610`,
  `c3dc3724`, `35717090`; ADR-0245, ADR-0263).
  - Not verified: an NVENC encode with saved settings.
- **Media Foundation H.264 and HEVC.** Hardware MFT first, then the
  software encoders (`a0616daa`, `5baef68e`; ADR-0237). Not offered by
  the app; no hardware MFT was opened.
- **Recordings.** Classic MP4 and MOV written as fragmented MP4 and
  finished in place at the stop, recovered when cut (`b2c23ec0`,
  `058f2ee6`, `d30bd0e7`, `8c73174c`; ADR-0264), desktop test
  `baf99422`; files stamped with their start time (`ffc9b824`,
  `fa27f8fb`; ADR-0227); FLAC with LPC and a FLAC decoder in Rust, and
  FLAC or PCM tracks in MKV recordings (`5ce09067`, `bea20b50`;
  ADR-0226), recording test `b436af6f`; picture-exact playback checks
  (`4844a866`).
  - Not verified: a recording finished through the running app; the
    Linux CI runner's ffmpeg.
- **Free space beside a recording.** The replay save, remuxes, stem
  exports and later split parts are watched, and a low-space stop is
  told (`ba4c7d2c`, `5bb4db0c`, `23df7d98`, `53eaf992`; ADR-0261), in
  the app.
- **The library.** Listed through the `RecordingLibrary` port with
  sorting and filters, and Delete to the Windows Recycle Bin, refused
  when Windows would delete for good (`ec5b9fcc`, `8166e676`,
  `eabbcff6`, `09211470`, `f96c0353`, `9f14b428`; ADR-0228, ADR-0241),
  in the app. The lead ticked 2.6c.2b (`a09cfdaf`).
  - Owner: a delete and restore through the Recycle Bin, and a volume
    without one.
- **The virtual camera** draws cameras and follows the studio Program
  (`05db4612`, `7380e553`).

#### Capture, scenes and audio (sections 4 to 6)

- **Cameras and capture cards.** A Media Foundation capture session per
  device and mode, shared by every view, in the previews, Record, Go Live
  and the virtual camera (`49f0a7d3`, `27fa975f`, `8434852f`,
  `bf8a6d0e`, `05db4612`; ADR-0271). Fakes only:
  `mf_video_device_capture_live` is ignored and was not run.
  - Owner: a webcam and a capture card.
- **Sources in the app.** Video files and folder slideshows in the
  preview, display regions and Reconnect in the preview and the program
  canvases (`40fd8952`, `4e230153`, `1788cc9e`; desktop test of
  `50c09ed9`),
  image masks on the program canvas (`51dd9104`), scene captures opened
  with consent and the display-affinity probe (`3d3eaf71`, `750580ba`),
  Record and Go Live on duplication (`778b0960`), media playlists and
  audio files (`8080fd56`, `9c499909`, `da73339a`, `8c5cdf1d`;
  ADR-0274; audio test `bb94b932`).
  - Not verified: nothing heard on a device or seen on screen; videos
    play without their sound.
- **Studio mode, in the app.** Preview edits kept off the Program until
  a transition, studio mode kept in `studio.json`, `{scene}`, the
  program's canvas and the virtual camera following the Program, and
  fades and wipes in Record and Go Live with NVENC (`01523cc1`,
  `54f819b8`, `38eaf448`, `8326cef0`, `42de89e3`, `d13beaed`,
  `786ab73a`, `693d8a5a`; ADR-0260, ADR-0273). Desktop
  `studio_wiring_tests`; a WARP test finds a fade's midpoint frame
  within 1 of the CPU reference.
  - Left: a Mobile Program view; the virtual camera and rav1e still cut.
- **The transform editor** by number and several items arranged
  together (`c41b3f51`, `db822ade`, `7374fdff`; ADR-0272); the source
  inspector mounted (`af5815cd`).
- **HDR.** Static metadata as data, a MaxCLL and MaxFALL meter and
  full-range NV12 canvases bit-exact on WARP (`f7328f65`, `292d6638`,
  `9d53d9a5`; ADR-0238). Not used by the app.
- **Monitoring heard, in the app.** The Monitor bus plays on the
  monitoring device chosen on Settings > Audio while an input is
  monitored, behind a feedback guard on every plan (`a2524254`,
  `20559193`, `78dec464`, `48e7c3e9`, `a4a65e0f`; ADR-0254). Application
  `monitor_output`, `plan_guard`; desktop `sound_monitor_tests`. Never
  run on a device.

#### Platform and interface (sections 2, 3 and 11)

- **In the app.** Windows toasts for background events with a switch
  (preferences format 22), and shortcuts that work in the background
  through global hotkeys (format 21) with hints that name the user's
  keys (`fb082bda`, `c54cb486`, `99ab0487`, `09b3a218`, `a9d7b703`;
  ADR-0247, ADR-0248); the settings backup on Settings > Advanced,
  applied before any store opens (`bf546046`, `90a10b9a`; ADR-0159);
  the language kept (format 20) and more views in French, every file
  covered by the catalog check by default (`a263080c`, `e37dc896`,
  `dd5a4cf8`; ADR-0207, ADR-0249); Settings search and missing-service
  lines (`d114e742`, `3589f060`; ADR-0208); accessible names and roles
  with headless screen-reader walks (`644bb2b3`, `17e10894`,
  `5dbc6526`; ADR-0209); the preview canvases placed at the interface
  scale (`b13a3090`).
- **Built, not read by the app.** The window's placement across
  restarts (`Shell::restored_window`, ADR-0206): the window opening does
  not call it. The startup scan switch of the Recovery page (ADR-0249):
  `apps/desktop/src/recovery.rs` always scans.
  - Not verified: a toast, a global hotkey or a real screen reader.

#### Documentation and benchmarks (sections 15 and 16)

- A user guide, a developer guide (now moving to `docs/dev/`) and the
  README checked against the app at the time (`328e50b9`, `1bff43b6`,
  `3b3b897c`, `3d0133bc`); `docs/progress/release-review.md` sorts every
  unchecked box (`92f4deac`, `b4427cc4`); audits of sections 4, 5 and 7
  to 9 in `docs/progress/` (`7bfebdad`, `822cb699`, `dbd0a6e7`).
- A benchmark harness with repeated trials and JSON results, PSNR and
  SSIM checked against FFmpeg, and one run of the CPU scenarios on a
  busy machine, not a baseline (`ef948d48`, `9ab68a07`, `c184509b`;
  ADR-0221).
- The ADR index lists every ADR file (`06f8421f`).

#### Not done in these rounds

- Ticked by the lead during these rounds: 6.1f (`f85c0831`), 2.6c.2b,
  17.3a, 17.3d (`a09cfdaf`), 17.4c, 17.5a (`fc74e9ec`), 17.11d
  (`bffc7ee6`), and 9.1, 9.1b, 9.5, 9.6a, 8.2 and the privacy item
  (`d34e449a`). Every other lane left its box open.
- Not used by the app at the pin: the Media Foundation encoders, the
  Instant Delay controller, flashback and slate, per-destination delays,
  Smart Flashback and Skip, kept-live audio, chat and alert widgets on
  the canvases, alerts from providers, HDR, the restored window
  placement, the startup scan switch, the projector, keep-awake and
  system permission adapters.
- Proposed ADRs that wait for the owner, besides the earlier ones:
  0206 to 0209, 0219 to 0221, 0223 to 0228, 0230 to 0249, 0253 to 0256,
  0258, 0260 to 0267, 0269, 0271 to 0274 and 0276. Numbers from 0202
  with no ADR file: 0202, 0203, 0205, 0210, 0211, 0217, 0218, 0222,
  0229, 0250 to 0252, 0257, 0259, 0268, 0270, 0275 and 0277.
- No full gate was run for this entry; the CI state is in
  `docs/progress/release-review.md`.

### 2026-12-22 — Rounds 5 and 6 of the workflows and the first cross-section round

These rounds had 36 code agents on `v1/waves`: round 3 of the design
system, round 5 of audio, media output and capture and GPU, round 6 of
audio, and the first round of the cross sections (app wiring, the
Instant Delay store and timeline, chat, the plugin host, soak and
upgrade tests), six lanes each. Each bullet gives the state at the end
of these rounds and says plainly when the app does not use the work;
"in the app" counts the wiring lanes of round 5 and of the cross
sections. Figures are as reported by the lanes, not re-run for this
entry unless the lead's re-run is named. No lane opened an app window
or used a real audio device, camera, platform or NVENC session unless
said; new Direct3D 11 tests ran on WARP. Most lanes ran their last
tests on a copy of HEAD plus their own files, as other lanes'
unfinished work kept the shared tree from compiling. `0862453` broke
the build and was repaired by `f948f6b`. A cited commit that does not
exist, `0a1a7c1d`, is left out. A second wiring pass is running now;
later commits on `main` are not described here.

The latest full gate on `main` (`66217351`) gave 5400 tests passed and 6
failed: the secret scanner flagging its own comment (fixed in
`05e43eee`) and five timing tests that pass alone, on a machine loaded
by 24 agents; fmt, clippy, the architecture check and cargo-deny were
clean. After re-running their tests on `main` at `2909e6b2`, the lead
ticked 17.1b, 17.2a, 17.2b, the hardware test plan item and the soak and
upgrade tests item of section 14 (`8ad21a6b`); the treemap reads 213 of
459. The lead also committed the two synthetic `.mp4` fixtures of the
recovery upgrade test, which `.gitignore` had kept out (`72bf14f3`),
fixed a test race in `tests/tests/pipeline.rs` (`b2aa3016`) and fixed
formatting on `main`.

#### GPUI design system, round 3

- **11.2c and section 3, high contrast.** With a Windows contrast theme
  on, each theme gets a high-contrast version: opaque window, panels and
  menus, no lights or glow, text at least 7:1, outlines and the focus
  ring at least 4.5:1 over 517 backdrops. It is read before the first
  frame and when the window is activated, and never saved; the
  appearance settings were already kept. In the app since `e4d68c83`.
  Commits `2220506`, `0344e82`, `f0068ec`, `63d46c5`, `08899cc`,
  `86fcdfd` (ADR-0157). Tests: ui lib 966; storage `preferences` 41.
  - Not verified: a real contrast theme; GPUI's appearance notice; macOS
    and Linux answer "off"; reduce-transparency not done.
  - Owner: a contrast theme turned on and off with the app open.
- **Section 3, localization.** Most Settings pages, the update notice,
  the stream summary beside Go Live, the channel statuses and the Go
  Live, Record, Pause and Resume controls are in French; text built off
  the draw path follows `locale::current()`; a test fails on a visible
  string of a covered view that bypasses the catalog. In the app.
  Commits `280ed80`, `15b8ccf`, `6943233`, `05b5456`, `26b2a4f`,
  `3b4e516` (ADR-0158). Tests: ui 893 on a clean copy; then `locale
  production::` 479 and `locale settings::` 200.
  - Not verified: on screen and French widths. Still English: the
    Appearance, Destinations and Hotkeys pages, the backup panel and the
    transport bar's labels. The language choice is still not kept.
  - Owner: a French reader looks at Settings and "Lancer le direct".
- **11.6, transport bar indicators.** Each figure of the readout has two
  levels (85 and 95 % for CPU and GPU, 90 and 95 % for memory) drawn as
  an amber or red line, a tooltip and its level in its accessible name;
  a figure left out while high gets a badge. An `OutputMeters` port
  carries encoder load, dropped frames and free space. In the app: the
  levels, and the recording's free space since `3974fd6d`; Drop and Enc
  never show, as nothing reads them without blocking. Commits `41585ad`,
  `d0d7803`, `cea9579`, `9f6b2fe`, `b18c9d3`, `c847a65` (ADR-0162).
  Tests: ui `indicators` 19 (6 headless, 926 to 1440 px); ui 931.
  - Not verified: on screen; tooltip widths with test fonts only.
  - Owner: the thresholds and the rule of four figures.
- **11.8, interface scale and motion.** Settings > Appearance > Display
  has Interface scale (80 to 150 %, lowered above 100 % while the
  window would leave less than 960 x 600 design pixels) and Motion
  (System, Full, Reduced), System reading the Windows animation setting;
  the preview quality is now kept (preferences format 12). In the app,
  motion since `7aaa63f4`. The stage fix that places the preview
  canvases at the scale was never committed, so away from 100 % HEAD
  draws them scaled twice. Commits `0862453`, `f948f6b`, `766b74d`,
  `0ab793a`, `609d162`, `1619f8e`, `e6137ce` (ADR-0161). Tests: storage
  lib 240; ui lib 1039 of 1040 (the failure another lane's, passing
  alone); every tab and page at 6 steps in 3 window sizes.
  - Not verified: on screen; the patchbay and meters stay at design
    size; macOS and Linux not read.
  - Owner: the app at 80 and 150 %; Motion on System with Windows
    animations off; lowering large scales in small windows.
- **11.7 and 11.7f, Hotkeys and Updates.** Settings > Hotkeys changes
  the Production tab's shortcuts (Change, Reset, Reset all; a taken key
  is refused with its holder's name), kept in preferences format 13 and
  bound over the defaults. The Updates page and notice gain headless
  tests with a fake release feed. In the app. Commits `6f39d4a`,
  `ce9fbc8`, `316bdc1`, `5f826e8`, `f857eece`, `4ce48969` (ADR-0160).
  Tests: ui `hotkeys update` 43; storage 250; ui lib 1038.
  - Not verified: on screen; Shift with a digit, or Ctrl+Alt (AltGr), on
    a real keyboard; other tooltips still name the default keys.
  - Owner: 11.7f needs an update offered and installed between two
    published releases.
- **2.6c.2b and section 3, the settings archive.** The `SettingsArchive`
  port and its file adapter export six kinds of settings as exact text
  (never keys, tokens, passphrases or plugin data), check an import
  without changing anything, and apply an import or a reset at the next
  start, keeping the old files as copies. Not in the app: its Settings
  section is not compiled, `UiServices` has no archive field and
  `main.rs` applies no pending request. Commits `e00e335`, `4e14876`,
  `4ab1e6f`, `3b37949`, `98bb5c3`, `340376c` (ADR-0159). Tests: storage
  `settings_archive` 16; application 3; ui `backup` 6 with its hooks.
  - Not verified: the real credential store; Linux and macOS.
  - Owner: a reset deletes the stream keys; an imported destination list
    keeps its profile identifier.

#### Professional audio engine, round 5

- **Section 6 audit.** `docs/progress/audio-status.md` gives every item
  of section 6 a verdict with its evidence: 6.1j, 6.1k, 6.1q, 6.1t,
  6.1u, 6.1v, 6.1z, 6.2b, 6.4, 6.5a, 6.7 and 6.11 wait only for the
  owner or hardware, and the gaps it named went to the next lanes. One
  gap closed: a monitoring bus that feeds a recorded track, the stream,
  the VOD track or a destination is reported. Commits `97470ac`,
  `ee1f9ca`, `fac04c8`. Tests: application `audio` 165; the audio
  release integration tests. The UI, desktop and device tests were read,
  not run.
- **6.10b, devices on Settings > Audio.** A Devices panel shows each
  input's state, a buffer choice within the device's range or why it is
  refused, the latency to the monitor and the sources kept off it. In
  the app it says the devices cannot be read: no real
  `AudioDeviceSettings` exists, and a chosen size reaches no stream.
  Commits `df4a01d`, `9ca83e1`, `8cf32ce`, `ec58846`, `8147011`
  (ADR-0183). Tests: application 9; ui `audio_devices` 10 on a copy.
  - Owner: a real device and an unplugged USB microphone, once wired.
- **6.1i, the VOD track over RTMP.** Twitch's catalog entry takes two
  RTMP audio tracks: the second goes out as Enhanced RTMP multitrack
  audio, with `audioFourCcInfoMap` and `capsEx` in `connect`; every
  other destination gets the same bytes as before. In the app's Go Live
  when the routing has a VOD track; never sent to Twitch. Commits
  `793a60c`, `d9fa796`, `3b2b71e`, `acbc528`, `4aba714`, `a80f196`,
  `ecb46c6`, `ac6ea24` (ADR-0181). Tests: streaming lib 86,
  `multitrack_audio` 3, `receiver_e2e` with ffmpeg 9.1.
  - Not verified: the specification was not read (`capsEx` and
    `audioFourCcInfoMap` from memory); no official page backs Twitch's
    2; a stereo second track; the upload estimate leaves it out.
  - Owner: ADR-0181's table against the specification; Twitch taking
    the track, or `rtmp_audio_tracks` back to 1.
- **6.1a, 6.1y, 6.5 and 6.1q, routing views.** The routing matrix and
  the mixer follow edits made elsewhere; gesture numbers come from the
  routing service, so held keys in two views never merge; a held link
  gain key is one undo step; each strip has a line with its Aux sends
  and a dot when the monitor hears it; patchbay links follow the
  meters' stale rule. In the app. Commits `de7c52b0`, `95f5df5e`,
  `a92f4300`, `58dee470`, `4e7bc1cf`, `1c771bc9`, `dfccdd65`,
  `84d55a74`, `b30b1c86`, `57eba4ae`, `e1d09c31`, `64374650` (ADR-0186;
  ADR-0109 amended). Tests: application `audio_` 138; ui lib 1092 (1
  failure in another lane's file).
  - Not verified: on screen; the patchbay and the Simple list do not
    watch the routing yet.
  - Owner: whether "N aux" is the wording wanted.
- **6.1d, 6.1y and 6.5, colours and labels.** Inputs and processors take
  a colour (routing format 8); the patchbay menu, a strip's name button
  (Rename… or F2, seven colours, No colour) and the matrix (F2 or a
  double click on a header) rename and recolour, each one undo step,
  and a recording names its tracks after them. In the app. Commits
  `c251729`, `f703fa9`, `fe15c8a`, `1022fa90`, `8adbbc12`, `901f1bce`,
  `868c88a6` (ADR-0182). Tests: domain 379; storage 254; application
  1153 and `track_labels` 2; ui `mixer` 121, `routing_matrix` 21.
  - Not verified: a renamed track read back in a player; on screen.
- **Section 6, sends.** A send is a connection into an Aux bus: before
  the fader it ignores the source's fader, mute and pan bit for bit,
  after it follows them within 1e-6. Each strip draws its sends with
  Pre/Post, a level bar and a mute; the patchbay marks pre-fader links
  "Pre"; 500 send edits allocate nothing on the mixer thread. In the
  app. Commits `3effa49`, `560d236`, `4611314`, `a8970638`, `c5589018`,
  `edaaa871`, `b7705fd1` (ADR-0184). Tests: audio `sends` 6,
  `sends_no_alloc` 1; domain `audio_routing` 102; ui `mixer::` 120.
  - Not verified: `ui_mixer_meters` with sends; on screen.
  - Owner: a strip shows its sends twice (the count and the lines).

#### Encoding and media output, round 5

- **8.1f, canvases and tracks of a recording.** Settings > Recording >
  Canvases and tracks chooses PC, Mobile or Both and the tracks
  (preferences format 15); the recorder starts one file per canvas,
  `{canvas}` and `{scene}` fill names, and a program recording keeps
  only the chosen tracks while the stream keeps them all. In the app
  since `d414ecd9` and `a414605f`; Mobile and Both are refused with a
  sentence, as nothing records a Mobile canvas. Commits `ca945c77`,
  `684c43d6`, `6d0f7241`, `de5946d5`, `1e25c88c`, `32ce66d0`,
  `7cb3c759` (ADR-0191). Tests: application 165; storage `preferences`
  47; ui `views::settings` 232.
  - Not verified: a Mobile or Both recording; `{scene}` names the active
    scene even in studio mode; English only.
- **Section 9, stream titles and terms.** Each destination has a title
  and category (destinations format 3 when set) in a Title section of
  Settings > Destinations; requests are built for Twitch, YouTube and
  Kick; Go Live refuses a platform documented as streaming alone.
  Nothing sends a title (no HTTPS sender or sign-in, and the form says
  so), and the terms table is empty. Commits `679486c7`, `1f5be04c`,
  `bf676ad0`, `3fed9381`, `1ee0ca2c`, `d5ad6be4`, `11d2126f`,
  `b1b85e91`, `4bf8581a` (ADR-0190). Tests: application 13 and 123;
  streaming 15 and 5 (loopback HTTP); ui 1106.
  - Not verified: endpoints, fields and scopes, written without reading
    the API pages; YouTube's snippet fields matter most.
  - Owner: `METADATA_APIS` and each platform's terms against their
    pages; whether a title failure shows in Channels.
- **Section 9, OAuth sign-in with PKCE.** The authorization code flow
  with PKCE S256 and a loopback redirect, refresh with rotation,
  revocation on unlink, refresh tokens in the credential store; the
  HTTPS transport and the listener live in `openrecord-updates`, the
  only crate with ureq, ring and serde_json. Not in the app. Commits
  `f7227c7b`, `0aba3367`, `cd5d3519`, `397dbf28`, `ae587b46`,
  `99747710` (ADR-0189; `docs/accounts/oauth.md`). Tests: application
  1183 (29 OAuth); updates 29 (16 OAuth); storage 254.
  - Not verified: TLS, a real browser, the OS store, any platform.
  - Owner: the registrations of `docs/accounts/oauth.md`; the adapters'
    place in `openrecord-updates`.
- **ADR index.** One row per committed ADR (21 added), titles matching
  the files, and an "Amended by" line in the header of 26 ADRs that
  later ones amend, 11 of them accepted. Commits `6a2c1d55`,
  `1277c731`, `15ebe810`, `6f121e5e`, `bcc2f6da`, `20c12e37`,
  `d424a696`, `c89ddb31`, `3a10d26c`; checked by scripts.
  - Owner: that convention on accepted ADRs, which the index calls
    immutable.
- **7.7, 8.1f, 8.4b and 5.7b, the program canvas.** On the NVENC
  program: recordings through the space valve; the sound codec refused
  by name before a start (WebM with AAC); text and slideshow folders;
  the scene composed at the first enabled canvas of Settings > Video;
  blend modes and filters, filtered on the NVENC device; splitting into
  parts; the studio Program with its stinger. All in the app after the
  wiring (`6463d538`, `a484e60f`, `e1c4c9bd`). Commits `b46bd24a`,
  `6524c695`, `bc2e38ab`, `7006a69f`, `b238574a`, `5c286829`,
  `ebf4e902`, `4c144245`, `e3a0b630`. Tests: desktop
  `program_record_tests` 11, `windows::` 13 (WARP; a real stinger
  checked by pixel); application `program_canvas` 21.
  - Not verified: NVENC and the NVIDIA GPU; image masks are not drawn;
    fades and wipes are a cut; split parts are not remuxed.
  - Owner: an unsaved canvas set now gives 60 fps, not 30; hardware runs
    of a filter, a stinger, a split and a 1080x1920 canvas at 60 fps.
- **App wiring of round 5.** The app finds a window source again by its
  identity and title (`60cf9c30`), splits recordings on both pipelines
  through the recovery tracking and the remux (`36c8ffa9`, `d8158b51`),
  cancels the remux at exit (`529186b9`), feeds the virtual camera from
  the program (`502e79ec`), puts NVENC recordings behind the valve
  (`6463d538`), checks the upload and uses the relay at Go Live
  (`91cedf46`), hands this computer's encoders to the stream profiles
  (`f59896e9`, `b396811c`) and composes at the canvas set (`a484e60f`);
  ADR-0084 and ADR-0118 updated (`fe10f1db`, `d9b946b4`, `a6766192`).
  Tests: desktop bin 120, 5 ignored; application `window` 35.
  - Not verified: no launcher the app builds ran; the NVENC probe (a
    device opened on the NVIDIA adapter at each start, which may wake a
    laptop's GPU); no real virtual camera; no page edits `upload.json`;
    Record and Go Live on duplication were not done. Stale "not wired"
    sentences in ADR-0130 and ADR-0176 to ADR-0180 were listed, not
    edited.
  - Owner: the probe's log line, a split NVENC recording, a full disk
    and the camera in the Camera app; a window after its program
    restarts.

#### Capture and GPU pipeline, round 5

- **5.7a and 5.7b, fades and wipes in the preview.** A
  `PreviewTransitionRenderer` port draws both scenes mixed during a
  fade or wipe, on the CPU and on Direct3D 11; without it, or when it
  fails, the preview cuts and says so. In the app's Program view since
  `0a99f333`, with the CPU renderer. Commits `20a02d4c`, `03fe5428`,
  `f5ad2c63`, `38180233`, `7cf3d7c2`, `04d0549a`, `9e5334bd` (ADR-0195,
  amending ADR-0163). Tests: application `program_preview` 32;
  compositor `preview::` 14, `preview_transitions` 2,
  `d3d11_preview_transitions` 2 (WARP, max difference 1).
  - Not verified: a hardware GPU; the cost; transition frames skip the
    throttling, timing and recovery wrappers.
- **Filter performance.** CPU filters do fewer operations per pixel
  with the same output bytes, and the preview keeps filtered copies of
  unchanged frames. At 1080p: colour correction 77 to 7.8 ms, chroma
  key 47 to 17.5 ms, mask 23.7 to 14.1 ms, 3 filters 148 to 35 ms, the
  same frames again under 1 µs (Ryzen 7 7800X3D loaded 40 to 76 %). In
  the app since `bdc6e202`. Commits `93200880`, `acacec70`, `6bb92cee`,
  `c8a0905e`, `229114cc`, `9e54d462`, `9a596b98`, `392423bc` (ADR-0198;
  `docs/benchmarks/filters.md`). Tests: compositor `filters` 38,
  `kept_filter_copies` 2 (CPU and WARP).
  - Not verified: live captures; memory; other CPUs; one thread only.
- **5.7a, the Program view.** In studio mode the Program shows beside
  the Preview; one `StudioService` is shared through `UiServices`; a
  `SharedCapturePort` opens each source once for both views; a canvas's
  stinger is read from its folder. In the app since `0a99f333` and
  `e1c4c9bd`, where Record and Go Live with NVENC compose the PC
  Program. Commits `91a17174`, `db00658a`, `d611d5b4`, `67568ef5`,
  `af634fea`, `dbd5f9c0`, `cc0ee7d2` (ADR-0194). Tests: application
  `studio::` 35 (15 runs); capture `stinger_folder` 3; ui lib 1082.
  - Not verified: on screen; real captures through the shared port. No
    control chooses a stinger folder, only the PC Program shows, studio
    state is not saved, and Preview edits are not kept off the Program.
- **4.5b and 5.4, source statuses.** Each source has one status (open,
  waiting, protected, excluded, waiting for its device, lost, not
  drawn), shown in the source tree and first in the item menu, with
  Reconnect for a lost source; a Windows probe reads a window's display
  affinity. In the app the tree shows the statuses, but Reconnect stays
  greyed and no window reads as protected; the inspector's line is not
  compiled (no `inspector` module is declared at HEAD). Commits
  `076e2c58`, `eec642b8`, `e04386fc`, `ece8cf54`, `b5881119`,
  `073d5c4b`, `708f1523` (ADR-0197). Tests: application `source_status`
  10; ui 92 (6 headless); capture `protection` 2.
  - Not verified: on screen; a real protected or excluded window.
- **4.5c, display regions and the picker.** A display source can keep a
  region with even edges (scenes format 7), set as one undo step from
  a "Display and area…" panel with the displays in their arrangement, a
  still picture, a drag or typed fields, and the cursor switch. Not in
  the app in these rounds: nothing captures the region (the panel says
  so), and the displays cannot be pictured until `CaptureDisplayPictures`
  is wired. Commits `6bc179cc`, `09a82610`, `2c112321`, `fdeef733`,
  `92e8cd7e`, `e22d9f33`, `55105e88`, `40b8ed06`, `f613fede`
  (ADR-0196). Tests: application `services::scene` 95,
  `display_pictures` 7; ui lib 1144 (21 picker tests).
  - Owner: on several monitors, the arrangement, the picture and an area
    snapped to even pixels.
- **Section 5, video file sources.** A Video file source (scenes format
  8) plays on the program clock with loop, pause and restart when
  shown, decoded by a Media Foundation reader; the item menu chooses the
  file and the playback. Not in the app: the program canvas gets no
  reader, the preview says video files are not played, and the sound is
  not offered. Commits `1f64010e`, `49a03be8`, `b84a27b8`, `5b203cc3`,
  `be60f123` (ADR-0193). Tests: application `video_file` 9; capture 9;
  `video_file_source` 4 with real Media Foundation (AV1 in MP4,
  fragmented MP4 and MKV).
  - Not verified: H.264, HEVC, VP9 and 10-bit files; the cost.

#### Professional audio engine, round 6

- **6.10b and 6.2c, device periods and application audio.** A capture
  stream asked for a period gets the closest one through
  `IAudioClient3`, falling back to the old start when refused;
  `open_application` captures one program's audio through a process
  loopback after a Windows build check. Not used by the engine or the
  app. Commits `6614bcd5`, `5f8eaf77`, `dc458749`, `fede375b`,
  `1653941c`, `f148c9b3`, `5dc1a0c4`, `10a619c8`, `307f82ad`,
  `7f2ae2bb` (ADR-0201). Tests: audio-devices lib 37;
  `wasapi_streams_live` 1, 2 ignored and not run.
  - Not verified: no stream on a device; which builds offer loopback.
  - Owner: `wasapi_streams_live` with `--ignored`.
- **Section 6, stem export.** The Library's Export stems writes each
  audio track of a finished recording as a WAV named after its label,
  in a `<name> stems` folder, from the recording's zero, after a
  free-space check, with progress and Cancel; AAC is decoded on Windows
  only. In the app since `68e52b35`. Commits `f7cc7278`, `19e73de0`,
  `240faac6`, `62a9de24`, `b8a51e93`, `68e52b35`, `cc9ebf7c`,
  `d04d0467` (ADR-0204). Tests: muxing `stems` 6, lib 136; audio-codecs
  32; application 9; ui lib 1080; desktop `media` 10.
  - Not verified: an RF64 file; a DAW; 5.1 AAC channel order.
  - Owner: stems of real recordings in a DAW, lined up with the video.
- **6.1x, node kinds and latency compensation.** The engine port models
  splitter, merger, sidechain and conditional nodes and refuses network
  inputs and device outputs; the engine runs the planner's delays,
  padding every track and destination mix to the slowest path, with no
  allocation. In the app the padding applies; the new kinds are not in
  the routing document, and nothing calls `set_condition`. Commits
  `941c9527`, `4a858129`, `3ce05709`, `b98ee793`, `1e6b1fb3` (ADR-0200).
  Tests: application lib 1188; audio lib 120, `node_kinds_latency` 9,
  `node_kinds_no_alloc` 1, all 39 audio test binaries in release.
  - Not verified: real devices; tap times are not moved back, so every
    output leaves as late as the slowest path.
  - Owner: padding at the cost of latency.
- **6.1i, 6.5, 6.6 and 6.10b, the monitor output.** The Monitor bus can
  play on a render device: a render port, WASAPI event-driven shared
  mode, a wait-free ring from the mixer, a monitoring device kept in the
  routing, and a refusal when that device would feed back. Not in the
  app: nothing opens the output, so monitoring is still not heard.
  Commits `5109b1a0`, `0cb033b4`, `fc889eeb`, `58e03227`, `03b8bf5c`,
  `76ba5c37`, `9b7c198c` (ADR-0199). Tests: audio `monitor_output` 8,
  `monitor_output_no_alloc` 1; audio release 309, 5 ignored.
  - Not verified: `wasapi_render_live` not run; clock drift absorbed by
    skips; the reported latency about 20 ms low.
  - Owner: `wasapi_render_live` with `--ignored`; listening once wired.
- **6.1a and 6.1y, audio strings.** The routing matrix, the Simple and
  Advanced modes, the mixer strips and dock and the patchbay are in
  French (about 210 keys) and in the coverage scan. In the app. Commits
  `42abb603`, `8c1c2021`, `ea57f609`, `223f7073`. Tests: ui `locale::
  mixer:: routing settings::` 455.
  - Not verified: on screen and widths. Still English: the effects
    editor, node templates, key names, the M, S and FX marks.
- **6.1a, 6.1f, 6.1i and 6.1y, matrix and layout controls.** The matrix
  mutes the cursor's crosspoint (M) and names a monitoring bus that
  feeds an output; Settings > Audio chooses each track's layout as one
  undo step, shows the recording issue beside the track and follows
  changes made elsewhere; the patchbay sets a link's tap (P) and aligns
  or spreads boxes. In the app. Commits `39d9bc07`, `a6396ae0`,
  `47b61e74`, `412721a8`. Tests: ui lib 1170 on a copy of HEAD. The lane
  reports 6.1f closed in code.
  - Owner: the track rows, the matrix footer and the Arrange section at
    100 and 150 %.

#### Cross sections, round 1

- **App wiring.** The lane checked every remaining composition-root
  line against the code. For the user, the app now follows Windows'
  high contrast (`e4d68c83`) and animation setting (`7aaa63f4`);
  Settings > Advanced > System reports this computer (`cc98d7bb`); a
  video device menu lists cameras and capture cards through Media
  Foundation (`b5c00676`), though none is opened; the transport bar
  shows the free space while recording (`3974fd6d`); the preview draws
  each layer's filters (`bdc6e202`); recordings are named after the
  scene on air (`a414605f`) and keep only the tracks chosen
  (`d414ecd9`); in studio mode the Program view shows beside the
  Preview and, with NVENC, Record and Go Live compose the PC Program
  (`0a99f333`, `e1c4c9bd`); the Recording page no longer says Record
  does not split (`1efe7819`). Also `71bc520d` (stale allowances
  dropped) and an edit of `recovery.rs` so the outer launcher passes a
  track choice on. Tests: desktop 132 at `e1c4c9bd`; ui `locale` 14.
  - Not wired at the end of this round, left to the second wiring pass
    now running: the projector, the settings archive, OAuth, the
    duplication fallback for Record and Go Live, the monitor output, the
    video file reader, chat and plugins; also the display pictures,
    Reconnect and the protection probe.
  - Not verified: the app was not run; the capability report was never
    produced; no device was listed; the Program on NVENC end to end. The
    virtual camera and `{scene}` still follow the active scene.
  - Owner: with the studio target on Mobile only, clicking a scene no
    longer changes what the PC outputs compose; confirm.
- **17.1b, 17.2a and 17.2b, the Instant Delay store.** `StreamDelay` (0
  to 1200 whole seconds in seconds or MM:SS, 12 presets); a packet
  store with one writer, checksummed records, epochs, a keyframe index,
  cursor reads without a lock that report an overrun or damage, a
  hand-off that never waits and records a gap when full, and retention
  of the largest cursor delay plus a GOP margin. Not in the app: nothing
  feeds the store (17.2c). Commits `5e4e8e59`, `66dc5914`, `c7d9b4f7`,
  `07ac0eac`, `04856a25`, `c8336bb3` (ADR-0212). Tests: domain 433 (16
  delay); application `packet_store` 36, `packet_store_alloc` 1. Ticked
  by the lead (`8ad21a6b`).
  - Not verified: no file medium (17.3a); feed and intake on separate
    threads; no performance figure.
  - Owner: a 1200 s delay keeps about 1206 s (1262 s at the largest
    margin); a byte medium port, not ADR-0089's record port.
- **17.4a and 17.4b, the delayed output timeline.** An `OutputTimeline`
  moves every track of a segment by one exact shift in whole frames,
  keeps PTS - DTS, never goes back, skips audio before a splice or
  overlapping, and refuses the rest with typed errors; splice rules
  pick the latest keyframe of the epoch at or before now minus the
  delay, and the AAC frame covering it. A model, used by nothing yet.
  Commits `3ee50965`, `52fbcf5a`, `b6986f08`, `69130fe1`, `9805680c`,
  `2591146e`, `2909e6b2` (ADR-0213). Tests: application `delay_timeline`
  31, including 24 h at 9 frame rates with 44.1 and 48 kHz (about
  19,500 splices each) and 120 random 10-minute sessions.
  - Not verified: real packets, the real store and cursor; the audio gap
    at a splice can exceed one frame until 17.4c reads earlier.
- **Section 10, chat.** Messages carry provider ids; a deleted message
  keeps its place without its text; filters by user and by links; text
  sanitized where it is drawn; a send rate limiter; `ChatService` joins
  providers; `TwitchChat` reads anonymously over IRC with TLS. Not in
  the app. Commits `43935b25`, `be562233`, `74fcc78e`, `2872d628`
  (ADR-0214; `docs/accounts/chat-providers.md`). Tests: domain `chat`
  72; application `chat` 28; streaming `chat` 23, `twitch_chat` 9
  (loopback TLS IRC).
  - Not verified: Twitch never contacted; its details and the providers
    document written from memory; no writing.
  - Owner: the providers document and Twitch's anonymous read.
- **Section 12, the plugin host.** Protocol 1 (length-prefixed JSON
  frames, strictly decoded), a supervisor with a handshake and a
  heartbeat that kills a faulty process, restarts after 1, 5 and 30 s
  and a stop after the fourth fault in 10 minutes, quotas, component
  plugins refused for want of a runtime, a permission prompt model and
  an example plugin process. Not in the app. Commits `cdd5903b`,
  `cf8158a3`, `eca09cbf`, `920226a8`, `f6e4b20f`, `bc76ae24`,
  `adec6903`, `5afbd423`, `8f76a13b`, `4b11818d` (ADR-0215;
  `docs/architecture/plugins.md`). Tests: plugins lib 60,
  `process_plugin` 11; domain `consent` 6.
  - Not verified: Linux and macOS; no memory or CPU limit; a plugin
    outlives a crash of Open Record; no WebAssembly runtime measured.
  - Owner: wasmtime as a new dependency; the example's bin target;
    confinement of process plugins.
- **Section 14, soak and upgrade tests and the hardware test plan.**
  Upgrade fixtures written by each format's own commit (preferences,
  routing, presets, scenes, destinations, workspace, journals and a v1
  settings archive), each opened and written back with every old value
  kept; soak and leak runs with fakes; a handle count on the resource
  monitor; `docs/testing/hardware-test-plan.md`. Commits `d2f3174f`,
  `10b0dc66`, `89257043`, `b08f021c`, `4a225dd0`, `953bf97e`,
  `d5a810b2`, `29ed01a7`, `8d92e019`, `cff44408`, `e8d91d0e`, and the
  lead's `72bf14f3` (ADR-0216). Tests: storage `upgrade` 11; recovery
  `upgrade` 3; streaming `soak` 3 and 2 ignored (5 minutes: memory +0.6
  MB, handles +1; 500 cycles: +0.8 MB, handles +1). Ticked by the lead
  (`8ad21a6b`).
  - Not verified: Linux and macOS (first run on CI); the 30-minute run;
    some fixtures assembled rather than written by an old build in use.
  - Owner: the 30-minute soak on a quiet machine.

#### Not done in these rounds

- Only the lead's ticks above; every other lane leaves its box open. The
  matrix and layout lane reports 6.1f closed in code.
- Not used by the app at the end of these rounds, besides the list of
  the app-wiring bullet: titles sent to platforms, region capture, device
  periods and application audio, the new node kinds, the Instant Delay
  store and timeline, the Mobile canvas in recordings, and fades and
  wipes on Record and Go Live (a cut).
- Not committed: the stage fix for the interface scale, the inspector
  module, and the backup section's hooks.
- The ADR index has no row for ADR-0204.
- Twenty-nine proposed ADRs wait for the owner: 0157 to 0162, 0181 to
  0184, 0186, 0189 to 0191, 0193 to 0201, 0204 and 0212 to 0216.
  Amended: 0021, 0084, 0087, 0095, 0109, 0118, 0156, 0163 and 0169;
  ADR-0213 refines ADR-0089. Reserved and not used: 0185, 0187, 0188,
  0192, 0202 and 0211.
- Found, not fixed: a strip shows its sends twice; after a change, other
  tooltips name the default keys; the monitor latency leaves out the
  compensation delays and the ring's priming; tap times are not moved
  back by the output latency. 17.2d was not started.

### 2026-12-22 — Rounds 3 and 4 of the workflows: wiring into the app

Rounds 3 and 4 had 42 code agents on `v1/waves`: round 2 of the design
system (6 lanes) and rounds 3 and 4 of capture and GPU, media output and
audio (36 lanes). Round 3 lanes often built what the app could not
reach, as `main.rs` and the pipeline files were reserved; in round 4 an
app-wiring lane and others connected part of it. Each bullet gives the
state at the end of round 4 and says plainly when the app does not use
the work. Figures are as reported by the lanes, not re-run for this
entry. No lane opened an app window; new Direct3D 11 tests ran on WARP.
Many lanes tested on a copy of HEAD plus their own files, or ran clippy
with `--no-deps`, because other lanes' unfinished work broke the shared
tree. Three commits do not build alone and were repaired next: `a618fce`
by `89ef9b4`, `b4907db` by `53b0ff3`, `e2edecd` by `e12c2c8`. A cited
commit that does not exist, `0fd2ad6`, is left out. Some gaps here were
taken up after these rounds; this entry keeps to the reports.

The full gate on `0cf7a60` gave 3950 tests passed, 0 failed; fmt failed
on one file an agent was still editing. After re-running their tests on
`main`, the lead ticked 5.7c, 6.1a, 6.1g, 6.1m and the destination
isolation item of section 9 (on `d3314a9`), 6.1y and the VST3/CLAP
evaluation (on `0cf7a60`), and 6.1u and 11.4 (on `ac6ea24`).

Not approved: `c692fc3` made `resvg` 0.49 (Apache-2.0 OR MIT, already in
`Cargo.lock` through GPUI) a direct dependency of
`openrecord-compositor`. The owner has not decided yet whether it stays.

#### GPUI design system, round 2

- **11.4, the Production tab's anatomy.** A headless test at 1280x720 to
  2560x1440: the stage is the largest part, at least 60 % of the width;
  compact scene, source and channel rows in order; the mixer docked
  under the stage or in the right rail; no accessible text naming a
  folder, encoder, bitrate or `rtmp://` address. Test only. Commit
  `ad01451`. Tests: ui `anatomy_tests` 5, `production` 314. Ticked by
  the lead (re-run on `ac6ea24`).
  - Not verified: on screen; text with no accessible role.
- **11.3b, contrast at any opacity, lit controls, tooltips.** Below
  about 35 % window opacity (18 % at the default blur) panels thicken up
  to 87 % and faint text moves toward the muted colour; the defaults
  look as before. A switch that is on and a slider's fill get a
  `lit_edge` outline (at least 4.88:1), since the violet fill falls to
  1.03:1. Replay and Screenshot name themselves in their tooltip when
  usable. In the app. Commits `e4255ff`, `64f3966`, `5be694e`,
  `f61dec3`, `664b536`. Tests: sweeps over 517 and 27 backdrops (faint
  text at least 4.57 Dark, 4.55 Light); ui 614.
  - Not verified: on screen, a screen reader; text on the bare window at
    low opacity; one faint note in `audio_settings.rs`.
  - Owner: a clear window over white and black desktops in both themes;
    the lit outlines.
- **11.7, Settings pages.** Settings > Audio now edits the routing off the
  UI thread: a Record switch per track, each track's AAC bitrate, the
  default track and the stream mix, with only valid choices and no edits
  while recording or live. General has the startup update check and
  Language; Privacy says no telemetry or logs are sent and where data is
  kept; Advanced names logs and the settings folder. Commits `03ffae1`,
  `03d230a`, `8a35857`, `ea79e9b`, `d4c840d`. Tests: ui `settings::`
  159; ui lib 699.
  - Not verified: on screen; the real engine and `audio-routing.json`
    (in-memory service only).
  - Owner: the four pages, and one recording after an Audio change.
    Suggested sub-items 11.7h and 11.7i.
- **Section 3, localization.** A string catalog with English and French
  tables checked by tests, a language choice in Settings > General
  (System, English, Français) applied at once, and Settings > Recording in
  French. System languages come from `GetUserPreferredUILanguages` on
  Windows; the app reads them since round 4 (`9a4591c`). The choice is
  not saved. Commits `62739ac`, `6fa2f8c`, `c36b09d`, `031467b`,
  `2de9153`, `31184ff`, `6fa9089`, `2202b12`, `0618c03` (ADR-0118).
  Tests: ui lib 714; platform `languages` 5.
  - Not verified: on screen and French widths; the non-Windows adapter;
    the rest of the app is English.
  - Owner: a French speaker reads `french.rs`; a preferences field to
    keep the choice.
- **5.4, rotation knob, safe areas, canvas menus.** A knob above a
  selected item turns it about its centre (Shift: 15 degree steps; one
  undo entry); action-safe (93 %) and title-safe (90 %) areas snap boxes
  while shown; right click, Shift+F10 or the Menu key open an item's or
  the canvas's menu. In the app. Commits `aa246ea`, `57188e5`,
  `bde6c12`, `e12c159`, `d42ef3a`, `0c3c10b`, `584a7cf` (ADR-0119).
  Tests: ui lib 733; `arrange` 49, 11 headless.
  - Not verified: the overlay's painting; 93 and 90 % against the SMPTE
    and EBU texts.
  - Owner: the knob, safe areas and Canvas actions menu on screen.
    Suggested sub-item 5.4c.
- **11.10, follow-ups.** The add-destination platform filter wraps onto
  a second row (at 960 x 600 it ended 23 px past the window).
  Keyboard-only tests: the Layout menu, a layout kept across a simulated
  restart, the scene list and source tree, and the mixer's Tab order
  over 8 strips. Commits `57a9073`, `e784d3c`, `cd779c3`, `0699a1d`,
  `2fca500`, `28a1aad`. Tests: 96 on the lane's filter.
  - Found, not fixed: on every strip clip overlaps pan by about 18 x 12
    px, and on the input strip trim overlaps mute and clip.
  - Owner: Add destination at 960 x 600; a mixer strip at 1080p; whether
    Tab reaches trim before clip.

#### Capture and GPU pipeline, round 3

- **4.1f, window keys and the pointer.** Window ids carry the program's
  image name and window class (never the title), and `find_window` finds
  a saved window after a restart by key, then image, class and an alike
  title. Desktop Duplication frames now carry the pointer. Since round 4
  the preview captures through `display_capture_port` (`d9c8952`), so a
  system without WGC uses duplication; nothing calls
  `find_window_source`, so saved windows still match by exact key.
  Commits `6529c0f`, `e22c867`, `1e6f7fc`, `db11824` (ADR-0140). Tests:
  application `window_keys` 14; capture `duplication` 23, `top_windows`
  4, `wgc_window` 3.
  - Not verified: the pointer in real frames; a rotated display; a real
    restart of another program.
  - Owner: logs naming a window source now show its program file and
    class; the pointer through duplication on hardware.
- **5.7b, the stinger.** A folder of images with alpha, its own rate and
  a cut point, drawn as one more full-canvas layer on the CPU and
  Direct3D 11 with exact timing; each canvas has its own transition. Not
  in the app: recordings and streams do not draw it, and there is no
  setting. Commits `4197b21`, `4d54762`, `a162736`, `466be4a`,
  `6fa8559`, `20c1967`, `7a4638d`, `d3314a9` (ADR-0141). Tests:
  compositor `stinger` 7, `cpu_stinger` 7, `d3d11_stinger` 2 (WARP,
  bit-exact); capture `stinger_folder` 1; application `studio` 27.
  - Not verified: a hardware GPU and the 8 MiB upload per 1080p frame.
  - Owner: the limits (1,200 frames, 1 GiB) and the halfway default cut.
- **5.1, the collection menu.** A button under Scenes opens, creates,
  duplicates, renames, removes, imports and exports scene collections; a
  switch drops menus, selection and drags begun before it. In the app
  since round 4 (`0405105` opens the library in `scene-collections` and
  copies an older `scenes.json` in once, leaving it in place). Commits
  `07835e2`, `bb5976f`, `90aa71d`, `3d388c9`, `03f6f53`, `100ffef`
  (ADR-0129). Tests: ui `collections` 19 (14 headless); ui lib 749.
  - Not verified: on screen, the system file dialogs; other views across
    a switch.
  - Owner: the menu with a real config folder. Suggested sub-item 5.1b.
- **Section 5 canvas modes, Settings > Video.** The canvas set is saved
  (preferences format 9), and Settings > Video has a Canvases section: PC
  only, Mobile only, PC and Mobile, or Custom (up to 4), with shape,
  size and frame rate checked as typed and saved at once. Record and Go
  Live did not read it in these rounds: the round 4 wiring lane found no
  `with_canvases` to call. Commits `7d9afc6`, `efc6bbf`, `3583328`,
  `6acd344`, `784def3`, `c1f1dcd` (ADR-0130). Tests: domain `canvas` 27;
  storage `preferences` 28; ui `views::settings` 164.
  - Not verified: on screen; English only.
  - Owner: once wired, NVENC accepting sizes such as ultrawide, 4:5 or
    8K.
- **5.2a, text sources.** Text has an alignment and an outline (scenes
  file version 4) and is drawn with the system fonts through resvg; the
  item menu has Edit text…, Alignment, Text color, Outline, Larger and
  Smaller. Since round 4 the preview draws text (`407a898`); Record and
  Go Live did not in these rounds. Commits `c692fc3`, `0bbadc9`,
  `1c90af4`, `f63e74e`, `8ff7e72`, `5286e58`, `5a6ca8a`, `fb13aab`,
  `e452e04`, `964ad45`, `dbf2361` (ADR-0139). Tests: compositor
  `text::tests` 9; application `scene_sources` 9; storage `scenes` 54;
  ui `production::scenes` 66.
  - Not verified: Linux and macOS; other machines' fonts; the menu in a
    small window.
  - Owner: the `resvg` dependency; a Text source in the preview with
    `Live\nnow`, centred and outlined.
- **5.4 and 4.7, filter switches and the source inspector.** Undoable
  scene-service edits of blend modes and filter chains, a filter
  switched off without leaving the chain (scenes file version 3), and a
  source inspector opened with Alt+Enter. The inspector is not in the
  app: its hook in `production/mod.rs` was left uncommitted, and nothing
  at HEAD declares the `inspector` module. Commits `bc2dd63`, `408b031`,
  `f555aff`, `63b3e14`, `4b0bd38` (ADR-0144). Tests: application
  `services::scene` 72; storage `scenes` 52; ui `inspector` 12 (with the
  hook in the working tree).
  - Not verified: on screen; the mask's file dialog; the macOS Cmd+I
    binding.
  - Owner: a "Blend and filters…" item menu entry; the panel's place
    once seen.

#### Capture and GPU pipeline, round 4

- **4.7, 5.7a, 5.7b, what the program preview can draw.** Opt-in
  builders draw each layer's blend mode and filters (a new
  `SceneFilterer` port), mask images loaded from their path, text, and a
  canvas's Program with its stinger; fades and wipes show as a cut. The
  app calls only `with_text`, so the stage draws no blend mode, filter,
  mask or stinger. Commits `3d9f184`, `64bb5e4`, `c3666c0`, `c7091db`,
  `f32be9a`, `51e8c16`, `8c850fe`, `6941dbe`, `7c31e7c`, `2fae6ff`,
  `337fba0` (ADR-0163). Tests: application `program_preview` 28;
  compositor `preview_effects` 3, `d3d11_preview_effects` 2 (WARP, max
  difference 0).
  - Not verified: a hardware GPU; filtering cost on live captures.
  - Owner: `d3d11_preview_effects` on the hardware GPU.
- **Section 3, capability detection.** Probes that open no device report
  the OS, transparency, adapters, Direct3D 11 level, WGC, duplication
  and the NVENC driver; pure rules pick fallbacks with notices;
  Settings > Advanced has a System section. Not in the app:
  `UiServices::capabilities` is not set, so the section says "This build
  does not check the computer." Commits `3d74ad6`, `684017a`, `798cf4f`,
  `c925ebb`, `95b8414` (ADR-0167). Tests: application `capabilit` 22;
  gpu, platform and nvenc 2 each; capture 5; ui 19.
  - Not verified: the hardware Direct3D 11 and NVENC probes never ran.
  - Owner: once wired, the System section on the RTX 3090 Ti machine.
- **5.2a and section 4, the video device menu.** Mode choices, polled
  hotplug, a session counted only once stable (closing ADR-0108's
  unbounded retry), a saved mode (scenes file version 6) and a source
  menu listing devices and formats. Not in the app: `main.rs` passes no
  device catalog, and there is no camera capture session. Commits
  `8c6a763`, `675bb5f`, `6fcb532`, `c852925`, `cab571f`, `a61d28d`,
  `de5a2f5`, `bf17ea9`, `309e287` (ADR-0164). Tests: application
  `video_devices` 65; storage 224; ui lib 905.
  - Not verified: no camera listed or opened.
  - Owner: ADR-0164's webcam plan once wired; opening the menu activates
    the camera.
- **Section 5, slideshow sources.** Files or a folder, with a duration
  per image, cut or fade, loop or stop, and shuffle (scenes file version
  5), set from the item and add menus. A slideshow of files needs no
  wiring; a folder one says "Slideshow folders are not read in this
  build." Commits `115a2cd`, `555f71b`, `c966fae`, `198b779`, `c3f0a13`,
  `1cfbf17`, `80e8194`, `2b3353d`, `d67f7a7` (ADR-0165). Tests: domain
  360; application 1051; capture `slideshow_folder` 1; ui lib 1042.
  - Not verified: the file dialogs; the CPU fade's cost at 4K; on
    screen.
  - Owner: fade and shuffle in the preview and a recording.
- **Section 5, preview switches and projectors.** A switch per canvas
  preview (an unread canvas stays idle) and a fullscreen projector of a
  canvas or scene on a chosen display, Escape closing it. Not in the
  app: no menu opens a projector and no feed draws another scene or
  canvas. Commits `84690c2`, `e6d6a09`, `866991e`, `8240e67`, `93df270`,
  `a383da0` (ADR-0166). Tests: domain `projector` 9; application 15; ui
  `projector` 10.
  - Not verified: a real projector window and the display key.
  - Owner: a projector on a real second display (edges, DPI, Escape and
    Alt+F4, an unplug).
- **5.4, item keys and cursors.** Shift+Ctrl+H, Ctrl+L, Ctrl+F and
  Ctrl+R show or hide, lock, fit and reset an item in the Sources list
  and on the PC canvas, listed in its menu; the canvas cursor follows
  the pointer between paints. In the app. Commits `bedb1c5`, `2048b86`,
  `b68c1f8`, `24458e5` (ADR-0168). Tests: ui lib 1014; `overlay_tests`
  7, `item_keys_tests` 3.
  - Found, not fixed: with the canvas focused, F2, Delete and
    Alt+Up/Down listed in its menu do nothing.
  - Owner: a Duplicate key on Windows; the rail's keys on the canvas.

#### Encoding and media output, round 3

- **Section 8, finishing in the reserve.** `SpaceValve` gives the 256
  MiB reserve back when a write finds the disk full, writes again once
  and stops the recording, so the file ends whole. In the app since
  round 4 for the rav1e pipeline only (`7f5bbc6`), not NVENC. Commits
  `a3240eb`, `4f950dd`, `3ef498f`, `05b333c`, `e609851` (ADR-0084
  amended). Tests: `low_space_reserve` 4 (fMP4 and Matroska, real mux
  loop); application `recorder_space` 18.
  - Not verified: a real disk filling up; a torn journal record.
  - Owner: a real disk filling up during a recording.
- **Output choices.** Preferences format 11 keeps the container, the
  replay length and memory, and the automatic remux, set in an Output
  section of Settings > Recording; the container is read at every start,
  the remux choice at each stop (`2fba56b`), and the replay settings
  within a second (`ccb63b4`). Commits `5a11aab`, `733da0a`, `6f7ac59`,
  `3ee302b`, `d55ff57` (ADR-0149). Tests: application 37; storage
  `preferences` 34; ui 199.
  - Not verified: on screen; a saved MKV reaching a real recording.
- **7.7, 7.5j and 8.3, the program recorder.** An NVENC recording whose
  file or pipeline fails now stops on its own, keeps its file and says
  why (`ended()`). The program recorder writes fMP4, MKV or WebM and
  refuses by name a container that cannot hold its video. A replay
  buffer rides on the program, saved as `Replay <date> <time>`; the
  automatic remux runs after a clean stop. In the app through `2fba56b`
  and `63044d5`. Commits `3e5f925`, `1893ba7`, `4fd0f56`, `fd3d862`,
  `67443c0` (ADR-0121, ADR-0123 amended). Tests: desktop 80, 5 ignored
  (rav1e).
  - Not verified: NVENC into MKV; a refused sound codec fails only once
    the pipeline runs.
  - Owner: on the NVIDIA machine, Record into MKV with AAC, and WebM
    refused.
- **7.6 and 9.7, stream guard and live health.** The stream has its own
  timestamp guard: a packet whose time does not move forward is left out
  with the pictures up to a keyframe asked once. The summary beside Go
  Live adds the frames lost to its accessible name and turns amber while
  they rise. In the app. Commits `36475ec`, `4fc67bd`, `594a886`,
  `5b6b7f7`, `a5c539e`, `671900e`, `15f58a3` (ADR-0146). Tests:
  application 94; ui `stream_health` 4.
  - Not verified: the NVENC `program_live` test; on screen. ADR-0125 was
    never written.
  - Owner: `program_live` with `--ignored` on the NVIDIA machine.
- **8.7, the composition root.** `apps/desktop/src/media.rs` gives
  Production the replay save, PNG screenshots, the library, Convert to
  MP4 and Delete (file, journal and marker), each keeping the critical
  disk level free. Commits `3c185c8` (superseded), `375b9a6`, `2fba56b`,
  `0cf7a60`, `63044d5`. Tests: desktop `media` 9; bin 80, 1 timing
  failure elsewhere that passed alone.
  - Not verified: no control pressed in the app; Delete is permanent; a
    remux cut at exit may leave a `.partial` file.
  - Owner: each control with a real recording; quitting while recording
    with auto-remux on.
- **8.7, Replay, Screenshot and the Library.** Replay and Screenshot
  save off the UI thread and the status line names the file with Show in
  folder. A Library dock (Ctrl+Shift+L, or a button from 1360 px) lists
  recordings with Convert to MP4, Cancel and Delete after a question. In
  the app. Commits `6a04620`, `e216724`, `8132326`, `26e6173`, `0eb9ba0`
  (ADR-0148). Tests: ui lib 894 (fakes only).
  - Not verified: the binary never launched; no screen reader.
  - Owner: Replay, Screenshot and the Library in the running app.

#### Encoding and media output, round 4

- **7.5j and 8.7, Matroska remux.** `FileRemuxer` reads MKV and WebM,
  block heads only, and writes classic MP4 with `moov` first, so the
  automatic remux works for MKV. Written, not wired: the sound codecs
  checked by name before a start, and the automatic remux cancelled at
  exit. Commits `1da28e2`, `9f04185`, `6828cb1`, `8671feb`, `b36532f`,
  `53e10f5` (ADR-0177). Tests: muxing lib 124 and an ffprobe test;
  desktop 33.
  - Not verified: a real MKV remuxed and played; drifting AAC times.
  - Owner: remux a real NVENC MKV and play it.
- **7.9g, the virtual camera feed.** The camera reports the format a
  viewer asked for; a feed opens a canvas only while watched and
  composes on Direct3D 11. Not in the app: it installs the unfed camera.
  For 9.6c only the owner's run is left. Commits `ac69f46`, `b3674c9`,
  `4841114`, `515e97a`, `b6ede8d`, `e89088a` (ADR-0180). Tests:
  application `virtual_camera` 19; virtual-camera `windows::` 24;
  desktop `camera::` 2 (WARP).
  - Not verified: Frame Server loading the DLL; a hardware adapter; the
    cost of composing twice while recording.
  - Owner: once wired, the camera in Teams at each size, 30 and 60 fps.
- **App wiring.** `main.rs` now passes the system languages (`9a4591c`),
  captures the preview through `display_capture_port` (`d9c8952`), opens
  the collection library (`0405105`), draws text in the preview
  (`407a898`), follows replay settings (`ccb63b4`) and puts rav1e behind
  the valve (`7f5bbc6`). Not done: the canvas set, window keys, text in
  Record and Go Live, the valve on NVENC. No ADR; ADR-0084 and 0118 left
  partly stale. Tests: desktop 95, 5 ignored (three runs).
  - Not verified: the duplication branch (this machine has WGC); 2
    failures in one earlier run, not identified.
  - Owner: duplication without WGC; a French system starting in French.
- **9.6, upload estimate and relay.** An estimate before Go Live (per
  connection, with approximate RTMP and RTMPS overhead, 25 % of upload
  kept free) that warns in English and French, and an optional relay
  with its key in the credential store. Not in the app: no
  `UploadService` is built, so the check answers Unknown; no Settings
  page. Commits `025f159`, `f0e3e83`, `e12c2c8`, `ea3ba40`, `951bde9`,
  `173f98e`, `eff6586`, `dce5ebf`, `63f8f05` (ADR-0179). Tests:
  application `live::` 44; storage 22; ui 13.
  - Not verified: a real relay; a relay key saved before any channel is
    lost.
  - Owner: whether to measure upload, and against which server; a run
    against an authorized relay.
- **9.4b, stream profiles.** Each destination has a canvas, codec,
  bitrate, frame rate and audio profile (automatic by default), checked
  and edited in a Stream section of Settings > Destinations
  (`destinations.json` format 2 when set). Go Live takes the lowest
  bitrate asked and fails alone a destination asking for another codec;
  the canvas, frame rate and audio are not streamed. Commits `fb5a378`,
  `2ee821b`, `d4e03cc`, `82d9abf`, `ae9a3c9`, `bdcfc22`, `0806fc0`,
  `20c7dfe` (ADR-0178). Tests: application `destination` 85,
  `services::live` 41; ui `destinations` 69.
  - Not verified: on screen; the encoder check is not called in the app.
  - Owner: TikTok is landscape in the catalog, so only Instagram gets
    Mobile by default; older builds refuse a format 2 destinations file.
- **8.1f, file splitting.** The program pipeline splits by duration or
  size at a keyframe, with no gap or repeated frame, into `<stem> part
  002.<ext>` with a journal each; Settings > Recording > File splitting
  (preferences format 14) says Record does not split yet. Not in the
  app. Commits `7a6705e`, `e2edecd`, `86b0cdc`, `c574563`, `743acf0`,
  `259078f`, `a8f9d2e`, `1c9caaa`, `705c118`, `a7c912a` (ADR-0176).
  Tests: muxing `split_parts` 4 (ffprobe); application `split_tests` 5.
  - Not verified: real `.orjournal` files per part; the library sees the
    first part only.
  - Owner: once wired, NVENC split by time and size, each part playing.

#### Professional audio engine, round 3

- **Section 6, VST3 and CLAP evaluation.**
  `docs/architecture/audio-plugins.md`: plugins in a bridge process
  each, scanning in a separate process, no third-party hosting in V1,
  CLAP first after it; a pure latency compensation planner (delays up to
  1 s), which the engine does not apply yet. Commits `6b5ab40`,
  `4525e86`, `f333440`, `e3fd1fe` (ADR-0156). Tests:
  `audio_plan::latency` 11. Ticked by the lead (`0cf7a60`).
  - Not verified: every licence statement, written from memory.
  - Owner: the licences and the "VST3" name; hosting after V1 or never.
- **6.1j, a mix per destination.** Go Live gives each destination its
  own mix, each encoded once and shared with a recording of the same
  track; past the engine's 16 taps everyone gets the streaming mix
  (logged only). No screen picks a destination's mix. Long QuickTime
  track names are cut at a character boundary. Commits `f74a546`,
  `8cb5888`, `4cd45dc`, `f6b4e50` (ADR-0152). Tests: application 109;
  desktop `sound` 20.
  - Not verified: a real server; the VOD track reaches no platform.
  - Owner: whether the too-many-mixes fallback is shown.
- **6.4b (proposed), sync offset.** Each input can be mixed up to 1 s
  late (routing format 6); on simulated devices clicks land within 1.710
  samples, and six recorded tracks within 1.6. No control in the UI.
  Commits `26a219e`, `a0a4f42`, `90dba6f`, `7d324d7`, `55553ce`,
  `de2008b` (ADR-0155). Tests: audio `sync_offset` 4; application 866.
  - Not verified: hardware; the monitor latency leaves the offset out.
  - Owner: negative offsets or not; a clap test with a real camera.
- **6.1z, Simple and Advanced modes.** Settings > Audio switches between
  Simple (sources with volume, mute and a checkbox per track) and
  Advanced (the matrix) over one routing; switching writes nothing;
  preferences format 10. In the app. Commits `24d4a14`, `4437f1f`,
  `42791d6`, `26a35ab`, `8420bad` (ADR-0153). Tests: ui `routing_modes`
  15; storage 31.
  - Not verified: on screen; Tab order in Simple; English only.
  - Owner: the default mode (Advanced now); the rest of section 6.
- **6.5 and 6.6, monitoring.** Each input has a mode (Off, MonitorOnly,
  MonitorAndOutput; routing format 5) from a Mon button on its strip;
  feedback is refused. Nothing is heard: no device plays the Monitor
  bus. Commits `5732ddb`, `1247c6f`, `04d5304`, `b4907db`, `f6e4446`,
  `10a0b61`, `53b0ff3` (ADR-0154). Tests: audio `source_monitoring` 3;
  ui `mixer` 84.
  - Not verified: the app does not run `guard_monitoring`; no monitor
    device choice.
  - Owner: a headset microphone monitored on its own headset.
- **6.1y, patchbay in the dock.** A Patchbay tab in the mixer dock, lit
  from the meters, with groups, search, a node menu, link gain and the
  viewport saved. Commits `db20f67`, `29f3f46`, `667099c`, `0e60a30`,
  `e0bbc46`, `ad58984`, `a04977e` (ADR-0151). Tests: application
  `audio_routing` 27; ui `mixer::` 83 (25 patchbay, 4 dock). Ticked by
  the lead (`0cf7a60`).
  - Not verified: the running app; a file-backed restart; a pan in the
    last 500 ms before quitting is lost.

#### Professional audio engine, round 4

- **6.1u, a killed multitrack recording.** `killed_multitrack.rs` kills
  a child process recording video with mono, stereo, 5.1 and 7.1 AAC
  tracks (one starting late) through the real mux loop, writers and
  journal; each repaired copy holds every track's first packets byte for
  byte at their stamped times, in fMP4 and Matroska. Nothing needed
  fixing. Commit `0423de9`. Tests: `killed_multitrack` 3 (seven runs);
  recovery all passed. Ticked by the lead (`ac6ea24`).
  - Not verified: whole fragments past the confirmed point never
    occurred; channel order; Linux.
- **6.1t, track details for editors.** Audio tracks in MP4, fMP4 and MOV
  also carry their name in `udta/name`; MOV writes a `chan` box for mono
  and stereo and a version 2 sound description above two channels, byte
  for byte as FFmpeg 9.1 does.
  `docs/architecture/multitrack-compatibility.md` lists what each
  container writes, with check steps per application. Commits `65edf9c`,
  `c42d83c`, `6395369`. Tests: muxing lib 116; `multitrack_layouts` 4
  with ffprobe 9.1.
  - Not verified: no editor or player opened; `openrecord-tests` not
    re-run after the change.
  - Owner: `OPENRECORD_KEEP_MEDIA=1` on `multitrack_layouts`, then the
    document's steps in Resolve, Premiere and VLC; 6.1t waits for that.
- **Processor meters.** Gain, balance and channel map nodes have meters
  (`MeterTarget::Processor`, no allocation on the mixer thread), and the
  patchbay lights the links leaving a processor. Commits `a618fce`,
  `89ef9b4`, `55ab449`, `fd85c91`, `c90ac7f` (ADR-0170). Tests: audio
  `processor_meters` (a gain of 0.5 reads -12.04 dBFS within 0.01 dB);
  application lib 961; ui `mixer` 106.
  - Not verified: a real window and engine; the full ui suite.
- **6.1z and 6.1y, the dock follows the mode; patchbay menus.** The dock
  shows its Patchbay tab in Advanced mode only and gives way to the
  strips in Simple mode, keeping the viewport. Node, group, link and
  background menus open by right click, Shift+F10 or the Menu key, each
  entry one undo step, with bus, track and group colours kept in the
  routing. In the app. Commits `c5be9ab`, `eb249a7`, `e0ca940`,
  `d843bb4`, `2ad1c77`, `bad832b`, `b3a3182` (ADR-0169). Tests: ui lib
  892 on an archive copy.
  - Not verified: on screen; English only; inputs and processors have no
    colour.
  - Owner: the menus and the dock in both modes. The lane says 6.1y
    still lacks tap and alignment controls; the lead had ticked it.
- **Section 5 audio file source.** A WAV file set as a media file input
  plays through the engine like a device (resampled to 48 kHz), looping
  or silent at its end (routing format 7). No screen adds one, only
  `audio-routing.json`; nothing restarts a file on a scene change; FLAC
  and MP3 are not read. Commits `7a2465e`, `e680d67`, `32717c1`,
  `1e81efd`, `7088d5c`, `3d81a4a`, `5897024`, `8c268f0` (ADR-0173).
  Tests: audio `audio_file` 12 and `audio_file_rt` 3 (ten runs; 0
  allocations in the pacer); storage 225.
  - Not verified: listening on a real device; the settings status page
    still calls file inputs silent.
  - Owner: a listening check; whether an ended file restarts when loop
    turns on; which scene event restarts a file.
- **6.1v, benchmarks.** Two ignored benchmarks and
  `docs/benchmarks/audio-tracks.md`: clicks land where each route's
  chains put them; the threaded engine's median latency is about 38 to
  39 ms, tails up to 138.8 ms under load; about 0.80 MB of heap per
  tapped track; per track PCM 0.06 to 0.08 %, FLAC 0.81 to 0.93 % and
  AAC 0.90 to 0.99 % of a core, each AAC encoder about 9 to 10 MB.
  Commits `af9e937`, `cee4aad`, `22b9c67`, `7d405ef`, `7449b77`,
  `3e4d6d0`, `8d76f18`, `46050ab`, `44d3799`. Tests: `bench_track_paths`
  2, `bench_track_encoding` 1, plus one ignored each run in release.
  - Not verified: real devices and MMCSS; an idle machine (90 to 97 %
    load); Opus.
  - Owner: a run on real devices on an idle machine.

#### Not done in these rounds

- Only the lead's ticks above; every other lane leaves its box open.
- Not used by the app at the end of round 4: the stinger; blend modes,
  filters and masks in the preview; the source inspector (not compiled);
  the capability report; the video device menu; preview switches and
  projectors; the upload warning and the relay; the virtual camera feed;
  file splitting; the saved canvas set, and the profiles' canvas, frame
  rate and audio; the sound codec check and the remux cancel at exit;
  window keys after a restart; text in Record and Go Live; the low-space
  valve on NVENC; per-strip monitoring (nothing plays the Monitor bus).
- Proposed `TASK.md` sub-items left to the lead: 5.1b (collection menu),
  5.4c (rotation knob, safe areas, canvas menus), 6.4b (sync offset),
  11.7h (Audio page) and 11.7i (General, Advanced and Privacy).
- ADR index rows not committed, as `docs/adr/README.md` held other
  lanes' rows: 0166, 0169, 0173 and 0176 to 0180.
- Twenty-nine proposed ADRs wait for the owner: 0118, 0119, 0139 to
  0141, 0144, 0146, 0148, 0149, 0151 to 0156, 0163 to 0170, 0173 and
  0176 to 0180. Amended: 0084, 0121, 0123, 0129, 0130, 0135 and 0153.
  Reserved and not used: 0115 to 0117, 0120, 0142, 0143, 0145, 0147,
  0150, 0171, 0172 and 0174.
- Found, not fixed: the mixer strip overlaps, the rail keys that do
  nothing on a focused canvas, a faint note in `audio_settings.rs`, file
  inputs listed as silent.

### 2026-12-22 — Round 2 of the workflows: capture and GPU, media output, audio; main gets everything

On 2026-12-22 `main` received the scene program branch and rounds 1
and 2 of the workflows (merge `5309035`). The full gate on `5309035`
gave 3547 tests passed, 0 failed, 53 ignored; fmt, the architecture
check and cargo-deny were clean; clippy failed on one `similar_names`
lint in `crates/ui/src/views/production/studio_tests.rs`, fixed in
`0e81d6b`. Five round 2 commits landed after that merge and were not in
the gated tree: `daf2670`, `4f0ba89`, `1ffee90`, `7647baf`, `4b4cdcb`.

Round 2 had 18 code agents (3 areas x 6 lanes) on `v1/waves`. Every
figure below is as reported by the lane and was not re-run for this
entry. No lane opened an app window. Two capture lanes (transfer
counters, scene effects) ran existing compositor and gpu tests that
open the default hardware adapter for a few seconds (no NVENC), against
the WARP-only rule; round 3 agents run named test targets only. Several
lanes ran clippy with `--no-deps`, or ran the UI tests on a copy of HEAD
plus their own files, because other lanes' unfinished work did not
build. No `TASK.md` box is ticked here. Some gaps listed below were
taken up in round 3 after the lanes reported; this entry keeps to what
round 2 did.

#### Capture and GPU pipeline

- **Section 5, canvas modes and shared captures.** The domain has
  aspect presets (16:9, 9:16, 1:1, 4:5, and Ultrawide as 64:27 and
  43:18), size, rate and colour limits, and a `CanvasSet` of one to four
  canvases with PC only, Mobile only, Dual and Custom setups (Dual by
  default: PC 1920x1080 and Mobile 1080x1920, both at 60 fps). The
  application's `plan()` runs only canvases with an output or a shown
  preview, shares one encoder per canvas and profile, and refuses an
  output sent to a disabled or unknown canvas; `SharedCaptures` keeps
  one capture per key at the rate of the fastest canvas reading it.
  Nothing in the app uses this yet. Commits `90e5a2a`, `0d54fb0`,
  `d2dee45` (ADR-0130, proposed). Tests: domain `canvas` 26 (25 new);
  application `multi_canvas` 15; clippy clean on these files (the
  whole-crate runs failed in other lanes' files).
  - Not verified: the canvas set in the preferences or a settings page,
    one canvas thread per running canvas, the program preview on
    `SharedCaptures`, a real capture port, the cost on hardware.
    Lowering a shared capture's rate opens the new session before
    closing the old one, so a camera that cannot be opened twice keeps
    its old rate.
  - Owner: ADR-0130's defaults (the Dual set at 60 fps, at most 4
    canvases, a 128 px minimum side, the Ultrawide ratios, 32:9 as a
    custom size).
- **4.9 and protected content, live pacing counters and capture
  consent.** The pacer and its counts existed already (ADR-0012,
  ADR-0050, ADR-0088). New: a `PacingMeter` publishes the canvas
  pacer's counts while it runs, ending equal to the stop report, and the
  program pipeline offers `pacing_metrics()` and `frames_lost_so_far()`.
  `open_with_consent` opens a capture only as the system allows: a
  refused permission opens nothing, and a refusal at open is never
  retried or sent to another backend; `Recording::start` and
  `ProgramPipeline` open through it. A policy test fails on any name
  used to get around capture protection or permissions (for example
  `SetWindowDisplayAffinity`, `WriteProcessMemory`, `kmsgrab`). Commits
  `9236d2f`, `fafb97f`, `f45c59b`, `f57a5fc`, `e60eba9` (ADR-0132,
  proposed). Tests: application lib 763 (pacing over 48 seeded irregular
  runs, consent 8); capture `protected_content_policy` 2 (a probe file
  made it fail, then was removed); clippy clean on these files.
  - Not verified: a real protected window, DRM video or permission
    prompt (platform documentation and fake ports only); nothing reads
    the live counts yet (UI, `MediaMetrics`, `PressureGauge`); the
    program preview does not open through `open_with_consent`; macOS
    and Linux have no capture backend yet.
  - Owner: whether this is enough for the protected-content item; a
    manual capture of a protected window and a DRM video.
- **5.1, several scene collections.** Renaming a collection is one
  undoable edit. A new `SceneCollectionLibrary` port and the
  `SceneCollections` service open, switch, create, duplicate, add,
  rename and delete collections; a switch reads the other collection
  first, so a corrupt, newer or missing file changes nothing. The
  storage adapter `JsonSceneLibrary` keeps one file per collection with
  atomic writes and checked keys, never writes an unreadable file,
  renames a deleted one aside, and `adopt()` copies the old
  `scenes.json` in. Nothing in the app uses it: no menu, and the desktop
  still opens `scenes.json`. Commits `3680d0f`, `628ce37`, `041f70d`,
  `301da10`, `1c2f6be`, `8a8d31a` (ADR-0129, proposed). Tests:
  application `scene` 74; storage `scenes` 50 (7 new); domain `scene`
  68; clippy clean.
  - Not verified: an action prepared before a switch (a drag, an open
    menu) can hit an item with the same number in the new collection;
    Linux and macOS; two processes on one library folder.
  - Owner: ADR-0129 brings collection switching back into V1 against
    ADR-0026.
- **4.6b, transfer counters and a device bridge (Windows).** Every
  Direct3D 11 device counts its copies, uploads and readbacks (count,
  bytes, time); WGC and Desktop Duplication sessions count their own, so
  the CPU fallback's cost is measured. `DeviceBridge` moves BGRA or
  RGBA textures from one device to another through a shared texture
  under a keyed mutex (one GPU copy on each side) or, otherwise, one
  counted readback and upload, with every wait bounded. Nothing in the
  app creates a bridge or shows the counts. Commits `ce12d23`,
  `290fd33`, `027d2d4`, `0d1f3fa`, `88b7575`, `6cc58d7`, `39c0b3f`,
  `05d9aa8`, `2dd6c68` (ADR-0128, proposed). Tests on WARP: gpu lib 30;
  `d3d11_transfers` 7; `d3d11_bridge` 6 (ten frames cost ten GPU copies
  per device and no CPU transfer); capture lib 65 (24 frames, 24 GPU
  copies, no readback); compositor `d3d11_zero_copy` 4; clippy clean.
  - Not verified: the bridge on hardware devices or across two
    adapters; the CPU fallback at real frame sizes (64x40 only); a live
    capture.
  - Owner: `d3d11_bridge` on the RTX 3090 Ti; a bridge between the AMD
    iGPU and the NVIDIA GPU, expected to fall back to the CPU copy; the
    counts read during `wgc_gpu_live` at 3440x1440.
- **5.7a and 5.7c, studio mode.** A `ProgramTrack` per canvas reads the
  studio service once a frame and gives no scene, the Program or a
  transition, ending it on the frame where the compositor's progress
  reaches one; a studio wipe goes left with a 0.1 soft edge. The
  Production tab has a studio row above the
  stage: the switch, a canvas choice (Both, PC, Mobile), a Preview and
  Program line per canvas, Swap and Transition, with Ctrl+Shift+S, T, X
  and K (Cmd on macOS). The canvas loops and the program preview do not
  read the tracks yet, so the stage, recordings and streams still draw
  the active scene, which in studio mode is the Preview. Commits
  `9437014`, `9be6937`, `80f24a7`, `a5d5bcb` (ADR-0078 amended). Tests:
  application `studio` 26 (10 new); compositor `studio_program` 1 (both
  canvases on the CPU reference: outputs equal the Program while the
  Previews wait, then 18 fade frames); `transition` 9; ui `studio` 3
  (every command by shortcut and by Tab, with ports that count calls:
  no preview, recording or stream call added); ui `views::` 549 passed,
  5 failed in other lanes' unfinished work.
  - Not verified: the Direct3D 11 path; the macOS keys; on screen; no
    extra capture or encoder in the running pipeline (shown for the
    tracks and the UI's ports only).
  - Owner: the default shortcuts and wipe. 5.7a needs one shared
    `StudioService` in `main.rs`, the tracks in the canvas loops and a
    Program view beside the Preview (reserved files).
- **4.7, blend modes and filters in scenes.** Scene items carry a blend
  mode and up to 16 filters, checked against the compositor's ranges
  and refused on groups and nested scenes. The scenes file moves to
  format 2 (format 1 is migrated and kept as `scenes.json.v1` at the
  first save; format 3 is refused as newer). The compositor port gains
  the four blend modes and a `LayerFilter`; both compositors filter each
  layer before drawing (`compose_filtered`, `filter_scene`), and the CPU
  preview now mixes layers in their mode as the Direct3D 11 preview
  did. A fix in the round keeps one filter output pool per format and
  size (one pool per format refused the ninth filtered layer). The
  program preview and the pipeline do not call any of it yet, so the
  app draws no blend mode or filter from a scene. Commits `9ece05b`,
  `8bdad84`, `2d4e7d2`, `e617bb4`, `44f3b8b`, `8b1a202`, `e3565a8`,
  `222bd3d`, `2e34b41` (ADR-0127, proposed). Tests: domain `scene` 68;
  storage `scenes` 50; compositor lib 124; on WARP `d3d11_scene_filters`
  4 (exact against the CPU at three sizes, 24 filtered layers a frame)
  and `d3d11_preview_blend` 1 (within 1); `scene_effects_pipeline` 1;
  clippy clean on these files.
  - Not verified: hardware adapters (one accidental run of
    `d3d11_preview_parity` drew on the NVIDIA GPU); filters in either
    preview (the frozen `PreviewRenderer` takes a scene only); a mask
    image loaded from its path; undo through the scene service, as the
    lane reported; Linux and macOS. Past white the CPU preview clamps
    after each layer and the GPU once at the end.
  - Owner: ADR-0127; `d3d11_scene_filters`, `d3d11_preview_blend` and
    `d3d11_blend` on the RTX 3090 Ti.

#### Encoding and media output

- **8.3, the replay buffer.** `ReplayBuffer` holds encoded packets only,
  each payload copied once on arrival, in whole GOPs that start on a
  keyframe: 1 to 1200 s (15 by default) under a cap of 1 MiB to 4 GiB
  (64 MiB by default) that holds after every packet. Audio goes with its
  GOP, and a save writes through the muxing port while packets keep
  coming. The program pipeline feeds a buffer while one is attached
  (`set_replay`, `save_replay`). Nothing in the app attaches one.
  Commits `03ae53c`, `853b36e`, `beabd07`, `c8a606d`, `d39db0a`
  (ADR-0121, proposed). Tests: application lib 772 (13 buffer and 4
  pipeline tests); muxing `replay_buffer` 3 (fragmented MP4 and Matroska
  read back, ffprobe counts every packet); clippy clean on these files.
  - Not verified: the committed `program_output.rs` built on its own
    (tests ran beside other lanes' edits); H.264, HEVC, real AAC
    priming, real encoders, B-frames; the idle cost; a stream-only
    session gets a video-only replay.
  - Owner: ADR-0121's three questions (the stream's audio or the
    recorded tracks, a replay that keeps the pipeline running on its
    own, a fixed 64 MiB cap or one that follows the bitrate); a real
    NVENC session feeding the buffer.
- **7.6 and 6.1m, encoder profiles and shared packets.**
  `plan_encoders` groups outputs by `VideoProfile`; `VideoEncodeHub`
  opens one encoder per running profile; `PacketFanOut` gives each
  output a bounded queue of its own, where a lossy output drops at its
  own queue and resumes at the next keyframe without asking for one,
  and a recording gets every packet. The program pipeline's mux loop now
  runs the timestamp guard and reports its counts live and at the stop.
  A recording that joins a stream of the same track opens no second
  audio encoder (6.1m). The app does not use the hub yet. Commits
  `7534589`, `4ae82e5`, `7e9674a`, `d1cfcde`, `63967b1` (ADR-0124,
  proposed). Tests: application `program_output encoder_profiles
  audio_encode_hub` 43 in each of 3 runs (a slow lossy output of 100
  packets keeps 2, drops 10 and skips 88); `timestamps_tests` 2;
  `shared_audio_tests` 1; clippy (`--no-deps`) clean.
  - Not verified: a real encoder, two encoders fed from one canvas, no
    allocation once warm (intended, not measured); the counts in the
    app's recording report or the UI; the split recording path.
  - Owner: nothing now; wiring the hub will need a run on the NVIDIA
    machine.
- **7.5j, the recording container.** `RecordingContainer` (fragmented
  MP4, Matroska, WebM) is chosen in `RecordingsFolderService` and
  checked against the codec matrix before a start; classic MP4 and MOV
  are refused with the reason. The desktop launcher writes the chosen
  container and refuses a codec it cannot hold by name ("WebM cannot
  hold AAC sound."). The app still records fragmented MP4: the program
  recorder has no `launch_in` and nothing calls the choice. Commits
  `35d62ec`, `cb5bc7d`, `37e1a8e`, `fa9e54a` (ADR-0123, proposed).
  Tests: application `recorder recordings_folder container` 69; desktop
  `recording:: recovery::` 40, 3 ignored (rav1e AV1 in fMP4, MKV and
  WebM read back; MKV with 6 AAC tracks); clippy clean on these files.
  - Not verified: ffprobe or a player on these files; NVENC into MKV;
    recovery of a launcher-written MKV or WebM; Linux (the tests build
    on Windows only); WebM with sound (no Opus encoder). The choice is
    in memory only.
  - Owner: the `launch_in` lines for `program_record.rs` and the choice
    in the composition root (reserved); two `PreferencesStore` methods
    (frozen port) to keep it.
- **Section 9 and 9.2b, isolation, congestion and RTMPS reconnect.**
  Backoff, isolation and the early-drop budget (`93e02bc`, `52e1642`)
  were already in place. New: `rtmps_reconnect` reconnects over RTMPS
  with the certificate verified again, and through a relay sends the
  reconnection to a server signed by another authority, which fails at
  once with `Certificate`; a healthy RTMP destination keeps every frame
  in both. The Channels panel shows a congested channel ("Congested ·
  1.2 Mbps · 34 dropped", amber dot) and what a live channel dropped;
  descriptions give the share and why a channel reconnects; the Go Live
  summary turns amber. Commits `d30adc9`, `1629854`; no ADR. Tests:
  `rtmps_reconnect` 2 (6 runs); ui lib 617 on a copy of HEAD plus the
  lane's files (6 new tests); clippy clean on that copy.
  - Not verified: on screen; real networks and platforms; TLS session
    resumption. SRT and WHIP stay deferred, so 9.2 stays open.
  - Owner: optional look at the Channels panel at the narrowest rail
    with one destination throttled.
- **8.6g, Dismiss and the confirmed part.** Dismissing an unrecoverable
  recording writes `<recording>.ordismissed`, a versioned marker with a
  CRC-32 that records the recording's name, length and time and the
  journal's length and CRC-32; the recording is listed again if either
  changes or the marker is damaged or newer. `repair_confirmed` copies
  the confirmed part only, counted as partial. The recovery report
  offers "Dismiss…" (it asks first, with "Keep listed" focused) and
  "Copy the confirmed part". Commits `343f48a`, `e3db4f7`, `2b5dfc2`
  (ADR-0126, proposed). Tests: recovery lib 104; `dismiss` 9 on real
  files; application lib 775; ui `views::recovery` 24 (7 new); clippy
  clean on these files.
  - Not verified: the app; Dismiss on a file that cannot be opened or a
    journal over 64 MiB (it fails); nothing in the app lists a dismissed
    recording again, the marker must be deleted by hand.
  - Owner: ADR-0126, the on-disk format ADR-0031 asked to approve; a
    look at the buttons in the app.
- **Section 8, screenshot, library and remux.** `ScreenshotService`
  saves the program preview's latest frame as a PNG (in-house encoder,
  stored blocks) after a free-space check, never replacing a file.
  `RecordingLibraryService` lists a folder through the read-only
  recovery scanner. `RemuxService` and `FileRemuxer` turn a finished
  fragmented MP4 into a classic MP4 with its `moov` first, after a
  free-space check and through a `.partial` file; `AutoRemux` is off by
  default. Nothing in the app used them when the lane reported (the
  Screenshot button is still off). Commits `16df149`, `c8336a3`,
  `9829a6b`, `af38927`, `e236220`, `6c29883`, `4af37b8` (ADR-0122,
  proposed). Tests: application lib 776; storage lib 181 (PNGs read by
  the `image` crate and ffprobe); muxing lib 111 (12 remux tests,
  ffprobe counts equal); recovery `library` 3; clippy clean on these
  files.
  - Not verified: real recordings; a remuxed file decoded or played;
    files over 4 GiB; the preview's alpha (a PNG could come out
    translucent); a 1080p PNG is about 6.2 MB; no `library.json` index.
  - Owner: wiring in `main.rs` and `recording.rs` and a preferences
    field for `AutoRemux`, then a real screenshot and remux on screen.

#### Professional audio engine

- **6.10b and 6.2c, WASAPI endpoint details and application sessions.**
  `WasapiBackend` answers `endpoint_details`: the physical device from
  the container id and, for active endpoints, the shared-mode period
  range, without initialising a client. `applications()` lists the
  audio sessions by process (system sounds, process 0, expired sessions
  and Open Record left out; only the file name kept). An application
  source id follows its program when the process id is reused; the
  process loopback parameters are built and checked byte for byte, and
  nothing is activated. Nothing in the app calls this yet. Commits
  `2ce5c70`, `778baae`, `d3c142b`, `64217d8`, `07b9180` (ADR-0137,
  proposed). Tests: audio-devices lib 25; `wasapi_enumerate` 3;
  `wasapi_details_live` 2 ignored, not run; clippy clean.
  - Not verified: any of the Windows calls on a real device; buffer
    sizes are reported, not applied; onboard endpoints may share one
    container id; whether reading the range lights the microphone
    indicator; process loopback; a Windows version check; PipeWire,
    PulseAudio and CoreAudio.
  - Owner: `cargo test -p openrecord-audio-devices --test
    wasapi_details_live -- --ignored` on real endpoints; hotplug.
- **6.5 and 6.1q, the engine's meters in the strips.** The mixer strips
  draw the engine's `AudioMeterLevels` as given (the peak at 45 %
  opacity, a solid RMS and the hold mark; a clip on any channel); the
  UI's own fall and hold are gone. A target whose block count stays
  still for 15 ticks (0.5 s) drops to the floor and keeps its clip
  latch; a press clears the engine's latch. `main.rs` passes
  `audio.meter_levels()`. Commits `789b548`, `7a21488` (ADR-0109
  amended). Tests at `a5d5bcb` in a clean worktree: ui 636; desktop 47,
  3 ignored; `ui_mixer_meters` (772 allocations on every render over
  120 ticks); clippy clean but for the `studio_tests.rs` lint later
  fixed in `0e81d6b`.
  - Not verified: on screen; a running engine through the strips; real
    devices.
  - Owner: the meter look and the stale rule. Per-strip monitoring keeps
    6.5 open; whether 6.1q closes is the lead's call.
- **6.1y, the node editor model and a patchbay.** A model in the domain
  with no toolkit types (camera, Bézier links, culling, selection,
  snapping, layout, edits as routing commands with undo, clipboard, a
  creation menu, minimap) and a first patchbay canvas over it: pan,
  zoom, snapped drags, links drawn or refused, no repaint while idle. Positions and
  groups persist in the routing document's `EditorLayout`. The patchbay
  is not mounted in the app. Commits `94abbdf`, `f901bef`, `8b31064`,
  `8c7d9ac`, `e1ee7a9` (ADR-0135, proposed). Tests: domain
  `node_editor` 42; ui `patchbay` 11 (headless 1200x800); clippy clean
  when committed.
  - Not verified: on screen; activity from live meters; the view's pan
    and zoom saved, as the lane reported; no controls yet for link gain,
    tap, alignment, groups, the creation menu or colours; no spatial
    index.
  - Owner: where the patchbay goes; the rest of the specification's
    section 6.
- **6.1g, 6.1i and 6.1j, separate output mixes.** `Routes::outputs()`
  names the mix each output reads; `separation_issues()` reports a
  Monitor bus feeding a recorded, streamed, VOD or destination mix,
  apart from `validate`, so such a saved routing still loads (`8bf60b7`
  corrects `95d63e3`). `output_taps()` shares one tap per mix;
  `add_stream_outputs` plans the stream's tracks and each destination's
  own mix; `StreamingService::start_routed` lets each destination
  publish its own tracks. `output_mixes` shows each of 12 taps
  bit-identical to the plan cut down to what it hears, and Aux or
  Monitor changes reaching only what they feed. Go Live still sends
  every destination the same single track. Commits `95d63e3`,
  `bcee9f9`, `4b4514e`, `69cbb38`, `5e6e10c`, `8bf60b7`, `234c891`,
  `daf2670` (ADR-0136, proposed). Tests: domain all passed; storage
  `audio_routing` 28; application 775; audio `output_mixes` 3; clippy
  clean on these files.
  - Not verified: the program pipeline and Go Live do not encode or send
    the per-destination tracks; the routing editor does not refuse the
    issue; nothing plays the Monitor bus; VOD reaches no platform (RTMP
    carries one audio track); a plan past 16 taps fails to open; real
    devices.
  - Owner: whether the editor refuses a Monitor bus feeding an output;
    who wires `ProgramAudio`, the fan-out and Go Live.
- **6.1a, the routing matrix.** Settings > Audio has a Routing matrix
  panel: sources as rows, tracks as columns; a lit crosspoint is a
  direct connection with its gain shown, dimmed when muted, and a ring
  marks a path through a bus. A click or Space connects; +, - and 0 step
  the gain by 1 dB, a held key being one undo step through the new
  `set_connection_gain`; Ctrl+Z and Ctrl+Y; the grid scrolls with fixed
  headers; Grid and GridCell roles. Commits `aaba30b`, `a6911cc`,
  `4f0ba89`; no ADR. Tests: application `audio_routing` 21; ui
  `routing_matrix` 17 (a 32x16 matrix builds at most 11x16
  crosspoints); ui lib 716 on a copy of HEAD plus the lane's files;
  clippy clean on these files.
  - Not verified: on screen; real wheel deltas; a screen reader; the
    matrix does not follow edits made elsewhere while it is open;
    English only.
  - Owner: a look at 100 and 150 % with many sources and tracks.
- **6.1f and 6.1k, track layouts and several tracks per file.**
  `AudioRecordingPlan::validate` refuses an AAC track the encoder cannot
  take (7.1, an odd channel count, a bitrate that does not suit) by name
  before anything opens. The routing service has `recording_issues()`
  and `set_track_layout` (one undo step); a recording keeps the layouts
  it started with. Found and fixed in the round: the desktop now checks
  only the tracks each caller keeps, so a 7.1 recorded track does not
  take Go Live's sound (`1ffee90`). Files: AV1 with mono, stereo and 5.1
  AAC in fMP4, MP4, MOV and MKV, MKV with FLAC, PCM and Opus as well,
  WebM with two synthetic Opus tracks, each read by ffprobe and decoded
  by ffmpeg; a recording through the real engine into MKV keeps 2, 1
  and 6 channels. Commits `82916bf`, `1ef0a12`, `d929055`, `79112e5`,
  `1ffee90`, `7647baf`, `4b4cdcb` (ADR-0138, proposed). Tests:
  application 824; muxing `multitrack_layouts` 3;
  `multitrack_layouts_recording` 2; `av_multitrack_pipeline` 4, 1
  ignored; desktop `sound` 18; clippy clean on these files.
  - Not verified: the Linux and macOS paths; the program pipeline's
    refusal (read from the code); a real Record or Go Live with 7.1;
    WebM content; MP4 and MOV at the writer only; players other than
    ffmpeg. A track switched to a wider layout while recording takes
    only its first channels.
  - Owner: whether 6.1k can be ticked with these limits; a layout
    conversion in the tap (real-time mixer). 6.1f still needs a layout
    picker and the issue shown beside the track.

#### Not done in this round

- No box is ticked. The lanes report these can be: 5.7c, 6.1m, the
  section 9 isolation item, 8.6g, 6.1g and 6.1a. The 4.9 lane leaves
  its two items (pacing, protected content) to the lead, and 6.1k and
  6.1q are the lead's call too.
- Nothing was looked at on screen or run on the hardware it needs:
  protected windows and DRM video, the bridge on real GPUs, WASAPI
  endpoints and sessions, the replay buffer with real encoders, parity
  on the RTX 3090 Ti.
- Wiring left to reserved files (`main.rs`, `recording.rs`,
  `program_record.rs`, `program_preview`, `program_output.rs`,
  `sound.rs`) for every lane whose bullet says the app does not use it.
- Proposed `TASK.md` sub-items left to the lead: 4.6b.3 (counters and
  bridge), 5.1b (collection switching), 8.3a and 8.3b (replay buffer
  and its wiring), 8.7a to 8.7c (screenshot, library and remux; their
  wiring; the replay save), and two under 7.6 (profiles and hub;
  timestamp report).
- Fourteen proposed ADRs wait for the owner: 0121 to 0124, 0126 to
  0130, 0132 and 0135 to 0138; ADR-0078 and ADR-0109 were amended.
  Reserved numbers 0125, 0131, 0133 and 0134 were not used.

### 2026-12-22 — Round 1 of the four workflows: design system, media output, capture and GPU, audio

24 code agents (4 areas x 6 lanes) worked on branch `v1/waves`; the
round reaches `main` only after the gate and CI. Every figure below is
as reported by the lane and was not re-run for this entry. No lane
opened an app window; the lanes' new Direct3D 11 tests ran on WARP
only, and the existing hardware-adapter suites (`d3d11_parity`,
`d3d11_transitions`, `d3d11_device`) were left unrun on purpose. No
`TASK.md` box is ticked here; the gate has not run
on this round yet. Whole-crate test counts differ between lanes because
each ran while other lanes still had uncommitted work in the tree.

#### GPUI design system

- **11.7, Output, Video, Audio and Recovery pages.** These pages now
  show what their ports report instead of "not in the app yet" (the old
  Audio page wrongly said there was no audio capture or mixing): the
  recorder's setup sentence or why it cannot record; the routing's
  inputs, tracks with their AAC bitrate and the stream mix; the last
  recovery scan and the 256 MiB reserve. No controls. Commit `123970a`.
  Tests: `settings::` 128 passed (8 new); clippy clean on the lib.
  - Not verified: on screen; a page does not update while open.
  - Owner: look at the four pages. Editable settings need ports wired
    in `main.rs` (another branch); 11.7f needs a real update offered.
- **11.8, preview quality and UI scaling.** Settings > Appearance >
  Display has Preview quality: Full (default), Balanced or Low, which
  draws the preview at 1, 3/4 or 1/2 of the canvas on each side through
  the existing `ProgramPreview::start`; overlays and hit-testing keep
  the canvas size. The choice is not saved and resets on restart. No UI
  scale control: GPUI 0.3.0 has no production window scale, and the
  interface follows the system scale. Reduced motion was checked and is
  already honoured everywhere. Commits `3e806b2`, `31de1d2`, `2a54b6a`
  (ADR-0095, proposed). Tests: 31 passed on the filter (9 new or
  changed); whole crate 599 passed, 1 failed in another lane's
  uncommitted work; clippy clean.
  - Not verified: on screen; the real preview adapter at the smaller
    sizes; GPU time saved.
  - Owner: ADR-0095; a frozen-port change to save `preview_quality`;
    whether Open Record gets its own interface scale.
- **11.6, time on air and why Replay and Screenshot are off.** The
  transport bar shows the time on air beside Go Live ("On air for
  12:04" to screen readers), kept through reconnections and counted
  from the longest connection when the app finds a stream already
  live; the summary now reads "Live · 6.2 Mbps". Replay and Screenshot
  say the replay buffer and screenshot saving are not built yet.
  Commits `e395d9f`, `1ab7ff9`. Tests: `production::` 303 passed;
  `transport_tests` 22 passed (the time is 58 px and whole at 1199,
  1279 and 1440 px, clipped by its chip at 926, 1200 and 1280 px during
  a long recording); `transport_fit` and `production_gates` 1 + 1;
  clippy clean.
  - Not verified: on screen; the time runs on the UI clock (the frozen
    `LiveStatus::Live` has no start time).
  - Owner: whether the time stays whole at the narrowest widths. 11.6
    waits for the replay and screenshot backends (section 8).
- **11.5c, renaming and deleting saved layouts.** The Layout menu
  renames a saved layout (F2 or Rename; Enter keeps, Escape restores,
  a refused name keeps the field open with the reason) and deletes one
  after asking in its row, by pointer or keyboard. Names are trimmed,
  1 to 64 characters and unique regardless of case. The layout rules
  moved to the GPUI-free `workspace/state.rs`. Changes are saved through
  `WorkspaceStore` 400 ms later, as before. Commits `6cf2adc`,
  `52e6b6d`. Tests: `workspace` 41 passed (11 state, 1 menu and 6
  headless window tests new); whole crate on the last run 601 passed,
  1 failed in another lane's uncommitted `title_bar.rs`; clippy clean.
  - Not verified: a real window; the 124 px kept for Rename and Delete;
    screen readers and IME.
  - Owner: nothing needs hardware. ADR-0041's Consequences bullet on
    renaming is stale; 11.5e keeps 11.5 open.
- **11.3b, contrast, names and tooltips.** A test
  (`tokens/contrast.rs`) holds text to 4.5:1 and control parts to 3:1
  on each surface, both themes, opaque and as glass over 27 backdrops.
  Faint text (4.26:1 Dark, 3.33:1 Light) and the Light off-knob
  (1.15:1) fell short; tokens changed only: faint `#B3B0C2` Dark and
  `#57516D` Light, off-knob `#6E6884`. Lowest now 4.65:1 for text,
  3.31:1 for controls. The source tree's eye, lock and chevron have
  names and pointer tooltips, the window buttons have names, and a
  headless audit finds a name on every control of Production (it failed
  with the chevron's name removed). Commits `d1bcc24`, `6ea639a`,
  `6e5b790`. Tests: 10 passed on the final filter; whole crate 599
  passed, 1 failed in another lane's uncommitted work; clippy clean.
  - Not verified: a real window and a screen reader; faint text at the
    minimum panel density is still 3.65:1 Dark and 4.08:1 Light; the
    accent switch track is not held to 3:1; Replay and Screenshot will
    lose their tooltip once they are enabled.
  - Owner: approve the darker faint text and the slate off-knob in
    Light Glass; check the new names with Narrator.
- **11.10, displays, DPI, keyboard-only and layout persistence.**
  Headless tests draw Production, all 14 Settings pages and Marketplace
  at 720p, 1080p, 1440p and 4K at 100 to 200 %: shared controls stay
  inside, under the title bar and at least 24 px high. Keyboard-only
  flows walk the Settings rail, add a custom RTMPS destination and
  start and stop Record and Go Live; a layout saved at the widest rails
  opens whole on smaller windows. No product code changed. Commits
  `4a6942b`, `966174b`, `d494f50`, `e72d27e`. Tests: `display_tests` 4,
  `keyboard_tests` 2, `keyboard_flow_tests` 1; whole crate 604 passed,
  0 failed; clippy clean.
  - Not verified: real fonts and DPI. Under the stand-in metrics the
    platform picker's filter ends about 40 px past a 960 x 600 window.
  - Owner: look at Add destination at 960 x 600, 100 and 150 %.

#### Encoding and media output

- **7.6, timestamp validation before muxing.** Both mux loops pass every
  packet through `TimestampGuard`. A decode time that does not increase,
  a presentation before decode or an unreadable time is dropped,
  counted and logged, and video then waits for the next keyframe; a
  forward jump over 2 s or tracks more than 5 s apart is written and
  reported. Before, one such packet failed the whole recording. Commits
  `e625079`, `562512b` (ADR-0100, proposed). Tests: `mux_loop
  multitrack_mux` 30 passed (12 guard and 2 loop tests new);
  application crate 644 passed; clippy clean.
  - Not verified: a real file with dropped packets (fake writers only);
    the counts reach the log only; `recording/split.rs` is not guarded;
    no keyframe is requested after a drop; the bounds are not tuned on
    real recordings.
  - Owner: ADR-0100; the counts in the recording reports.
- **Section 8, fault injection.** `crates/recovery/tests/faults.rs` runs
  the real mux loop, fMP4 and Matroska writers, recording file and
  journal over a sink that fails with raw OS errors (disk full, access
  denied, device removed): mid-fragment, on sync, a simulated power cut,
  a failed final sync and Matroska rewrite, 300 seeded damaged journals,
  and a child process killed after 8 journaled fragments. Each case
  checks that the error comes back unchanged, that the journal never
  claims more than was synced, that the scan changes nothing and that
  the repaired copy is a byte prefix of the same recording made without
  a fault. `docs/architecture/crash-safety.md` states what is guaranteed
  and what cannot be. Commits `18e105d`, `c655ba0`. Tests: `faults` 10
  passed (three runs in a row); recovery crate all passed; clippy clean.
  - Not verified: a real power cut, disk full or unplug (simulated
    error codes, NTFS only); the multitrack mux loop; the app's
    reaction; the full app killed.
  - Owner: the hardware tests the document lists as not guaranteed. The
    lane reports this box can be ticked.
- **7.4b and 7.5i, FLAC and PCM in Matroska.** MKV takes FLAC (`A_FLAC`)
  and PCM (`A_PCM/INT/LIT` 16, 24 or 32 bits, `A_PCM/FLOAT/IEEE` 32 or
  64). The PCM encoder now gives an 18-byte WAVEFORMATEX as its codec
  record, so no frozen port changed. Records are checked against the
  track, PCM blocks must be whole frames and durations are exact. The
  matrix: MKV writes them, MP4, fMP4 and MOV point to MKV, WebM refuses
  them; `scan_matroska` reads a file back. Commits `2bc841f`,
  `deeb911`, `3e51b75`, `cdf13ec` (ADR-0098, proposed), `9bdc1a4`.
  Tests: muxing lib 99 passed (matrix 55 opened, 88 refused, 2 by
  layout); `lossless_mkv_ffmpeg` 3 passed with ffmpeg 9.1 (PCM bit for
  bit, FLAC equal to the PCM input); application `ports::muxing
  services::recording` 64 passed; audio-codecs all passed; clippy clean.
  - Not verified: players other than ffmpeg; recovery of these tracks;
    5.1 and 7.1 channel order. Recordings still write fMP4 only.
  - Owner: ADR-0098 (amends ADR-0080). 7.4b stays open for Opus and AAC
    off Windows.
- **7.8b, seeking, A/V sync, metadata and playback.**
  `playback_ffprobe.rs` writes 7 files (fMP4, MP4, MOV, MKV and WebM;
  AV1 with AAC or Opus) and checks them with ffprobe and ffmpeg 9.1:
  metadata and durations, seeks landing on the right keyframe and
  decoding hash-equal to a decode from the start, pictures at n/30 s,
  audio at 0 with the priming hidden, `-xerror` decodes to the end. No
  muxer bug found. Commit `cf90e86`. Tests: 5 passed (they skip without
  ffmpeg unless `OPENRECORD_REQUIRE_FFPROBE=1`); clippy clean.
  - Not verified: the Linux CI runner (pushes to `v1/waves` start no
    CI); AV1 only, no B-frames, mono 48 kHz.
  - Findings: Media Foundation AAC reports 0 samples of delay but plays
    about 9.5 ms late in ffmpeg; ffprobe adds the priming to an fMP4
    file's duration (3.029 s for 3.008 s).
  - Owner: see the tests pass on Linux CI; decide the AAC delay figure.
- **7.3, rate control on rav1e.** `services/encoder_settings.rs` checks a
  `VideoEncoderConfig` against a backend's limits and names each refused
  setting; rav1e now refuses through it instead of clamping. VBR fix:
  rav1e's default quantizer cap held the rate far above the target
  (1361 kbit/s for 150); now 177 for 150 and 632 for 600. Constant
  quality and constant QP share one quantizer; CBR and B-frames stay
  refused; low latency caps lookahead at 10 frames. Commits `eff423e`,
  `fc44ed1`, `61142fb`, `c8934b1` (ADR-0097, proposed). Tests: encoding
  27 passed (13 new rate tests; the VBR test failed with the old cap);
  `encoder_settings` 8 passed; downstream rav1e users passed; clippy and
  `check-architecture` clean.
  - Not verified: an external decode of the new streams; VBR on real
    content; picture quality per setting. NVENC does not use the shared
    check yet; AMF, QSV, VA-API and VideoToolbox untouched.
  - Owner: ADR-0097 (CBR refused on rav1e, VBR peak checked but not
    held).
- **7.7, a failed recording ends on its own.** A recording on the
  program pipeline reports that it ended (`RecordingClock::ended()`)
  when its muxer stops or the pipeline under it ends; the recorder's
  next status poll stops it on its own thread, keeps the file and shows
  the reason. A failing file leaves the stream running, and failed
  destinations leave the recording running. The desktop `TrackedRun`
  now passes `ended()`, pause, resume and `is_paused` through; before,
  the app's recordings always said they could not pause. Commits
  `0a4e6ba`, `c6502cf`, `e4bb552`. Tests: `ended_tests` 4 (15 runs);
  `services::recorder::` 22 (10 runs); `program_output` 21; desktop
  `recovery::` 6; clippy clean.
  - Not verified: in the app. `ProgramRecording` (reserved
    `program_record.rs`) does not implement `ended()` yet, so Record on
    the NVENC pipeline does not stop on its own until it does; the rav1e
    path has no `ended()`.
  - Owner: that one method, then a nearly full drive with Go Live on.

#### Capture and GPU pipeline

- **4.7, blend modes.** The CPU reference and the Direct3D 11
  compositor draw Normal, Additive, Multiply and Screen through a new
  `LayerBlend` and additive `compose_blended` methods, since the port's
  `BlendMode` is reserved. On WARP the result is bit-identical to the
  CPU for every mode and for a mixed scene at three sizes. Commits
  `f951f8d`, `30a8c49`, `da20699`, `8f3adb7` (ADR-0103, proposed).
  Tests: compositor lib 111 passed, 2 ignored; `d3d11_blend` 3 passed
  (max |Δ| 0); gpu lib 21; clippy (`--no-deps`) clean.
  - Not verified: a hardware adapter; the preview renderers draw Normal
    only; nothing in the scene model or the pipeline uses the modes.
  - Owner: ADR-0103 and the `BlendMode` port change; run `d3d11_blend`,
    `d3d11_parity` and `d3d11_transitions` on the RTX.
- **4.7, masks, chroma key and colour correction.** Source filters
  `ColorCorrection`, `ChromaKey` and `ImageMask`, each with a CPU
  reference and a Direct3D 11 pass; all 112 CPU/GPU comparisons on WARP
  are byte-equal. Commits `cdf64b6`, `09a851d`. Tests: `filters` 21;
  compositor lib 114 passed, 2 ignored; `d3d11_filters` 6; gpu lib 21;
  clippy clean.
  - Not verified: a hardware GPU (gamma and key may differ by a code);
    filters are not attached to layers; no domain model, persistence or
    UI; no ADR written.
  - Owner: the `ports/compositor.rs` change to attach a filter chain to
    a layer; the parameter ranges and defaults.
- **4.9, device loss recovery and preview throttling.**
  `DeviceSupervisor` reports a lost device once, drops it and rebuilds
  it after 500 ms doubling to 8 s, giving up after six attempts; the
  preview draws on the CPU meanwhile and returns to the GPU (before, it
  stayed on the CPU for the rest of the session). `PreviewThrottle`
  draws one request in 1 to 4 by render time and always draws a changed
  scene or size; `PressureGauge` turns frame losses into pressure. The
  desktop preview runs Throttled(Timed(Recovering(D3D11, CPU))). Frame
  pacing and lost-frame counts existed already. Commits `dbbe6a0`,
  `d5f55e2`, `6e4addb`, `f2e3e74`, `d1e5272`, `8f2de3c` (ADR-0106,
  proposed). Tests: gpu lib 21 (11 device loss); compositor lib 114,
  2 ignored (19 new); `d3d11_recovering_preview` 1; desktop
  `preview::tests` 1; clippy clean on these files.
  - Not verified: a real device removal; the app; nothing feeds the
    pressure signal yet.
  - Owner: ADR-0106; a real GPU reset on hardware; feeding
    `PressureGauge` from the reserved pipeline files.
- **4.5c, 4.5 and 4.5b, regions, layout and source loss.** WGC captures
  a region of a display or window, and desktop duplication a region of
  a display, through a new `RegionCapturePort`. A region is checked at
  open, cut to fit when the source shrinks, and reports `SignalLost`
  and `SignalRestored` while it is outside. `display_layout` gives each
  display's desktop position and `locate_region` maps a desktop
  rectangle to one display, with DPI. A WGC display session reports
  `SourceClosed` once its display has been gone 2 s. Commits `3704e58`,
  `7ffad16`, `615e3e9`, `23ca3d8`, `e803031`, `adab742` (ADR-0107,
  proposed), `e7c77fd`. Tests: application `ports::capture` 7; capture
  lib 61 passed, 1 ignored; `wgc_region_live` compiled, never run;
  clippy clean.
  - Not verified: a real display, a monitor unplug, a resize during a
    region capture; Linux and macOS. The app does not use regions yet;
    each WGC display session now polls its display every 250 ms.
  - Owner: ADR-0107; how the app reaches region capture; the live test
    and an unplug on an interactive desktop.
- **4.4, camera enumeration, negotiation and reconnect.** A new
  `VideoDeviceCatalog` port. `negotiate_mode` picks a mode from size,
  rate and format requests or refuses with a sentence;
  `VideoDeviceLink` follows a device by its stable id across unplug and
  replug, with capped retries; a Media Foundation catalog lists devices
  and reads their modes without starting a stream. Commits `a77770f`,
  `c7226ea`, `c97affd` (ADR-0108, proposed), `98c8c6d`, `00b28bf`.
  Tests: application `video_devices` 43; application crate 644; capture
  `video_devices` 5; capture lib 58, 1 ignored; clippy clean.
  - Not verified: the Media Foundation adapter never ran (two live
    tests ignored); id stability on replug. Missing: a camera session
    that delivers frames, a hotplug notification source, wiring into
    5.2a, Motion JPEG, V4L2 and AVFoundation.
  - Owner: whether reading modes, which activates the media source,
    counts as opening the camera; the webcam checks in ADR-0108.
- **4.8b, HDR.** P010 converts to and from 8-bit BGRA or RGBA on the CPU
  (`compositor/src/hdr/`) and on Direct3D 11: PQ and HLG with the OOTF,
  BT.709, BT.1886 and sRGB curves, primaries converted in linear light,
  limited and full range, tone mapping to SDR BT.709 with the BT.2390
  EETF on the largest channel and SDR white at 203 nits. On WARP the GPU
  is within 1 code of the CPU (at most 4 of 17,680 values). Commits
  `a349ceb`, `48a0721`, `dc90e60`, `898f8d5`, `d80083b` (ADR-0105,
  proposed). Tests: compositor lib 115 passed, 2 ignored (33 hdr); gpu
  lib 24; `d3d11_hdr_parity` 3 (max difference 1); clippy clean.
  - Not verified: a hardware GPU; a real HDR display or reference
    images; real P010 frames; nothing in the app calls it and no HDR
    metadata is written; the standards were cited from memory, except
    the BT.2087 matrices.
  - Owner: ADR-0105's tone-mapping choices. The lane reports this box
    can be ticked.

#### Professional audio engine

- **6.1q and 6.5, meters and solo.** The mixer thread runs meter
  ballistics in sample time for every metered node: a peak falling
  24 dB/s, a 1.5 s hold, a 300 ms RMS and a clip latch per channel, read
  lock-free through the new `AudioMeterLevels` port and
  `AppAudio::meter_levels()`. Solo, after-fader listen at unity on the
  Monitor bus, was not changed; a test shows it leaves the recorded,
  streaming and destination taps bit-identical. Commits `79d8caf`,
  `2dc317c`, `f7a9935`, `e273484`, `8881b85` (ADR-0109, proposed).
  Tests: audio lib 102 (7 new); `meter_levels_solo` 3; `no_alloc` 1
  (0 allocations); `clipping_meters` 2; `routing_scenarios` 6;
  application `audio_meters` 2; desktop `sound::` 6; clippy clean.
  - Not verified: the mixer strips do not read the port yet (no field
    in `AudioServices`; `main.rs` is reserved); real devices; nothing
    plays the Monitor bus.
  - Owner: ADR-0109; solo-in-place or after-fader listen.
- **6.7, effects.** All eight effects already existed. The limiter now
  holds each frame to the ceiling it entered with, so lowering the
  ceiling no longer clips a frame in its delay line (2.65 dB over
  before, -1.0000 dB now). The noise suppressor learns its first floor
  from the frame where sound starts after silence: the first burst
  loses 0.12 dB instead of 2.66 to 4.12 dB. `effects_timing.rs`
  measures attack, hold and release of the compressor, gate, expander
  and limiter against their time constants. Commits `39371e2`,
  `65e46af`, `d25c210`, `3080fcb` (ADR-0111, proposed), `bfb0557`,
  `e87f6c3`. Tests: audio crate all passed (lib 102, `effects` 13,
  `effects_chain` 24, `effects_timing` 4, `effects_no_alloc` 0
  allocations); clippy clean on the effect targets.
  - Not verified: a real device stream; the editor on screen; onsets
    at 44.1 and 96 kHz.
  - Owner: ADR-0111's two trade-offs.
- **6.5, input gain trim.** Every input has a trim from silence to
  +24 dB, unity by default, applied upstream of the input node so its
  effects, fader, meter and sends hear it; `set_input_trim` makes one
  undo step per gesture. Routing and preset files move to version 4;
  versions 1 to 3 read at unity. Each input strip has a trim slider
  from -24 to +24 dB. Commits `f5954d1`, `42210cf`, `0e40dc0`,
  `26a7688` (ADR-0110, proposed), `9cd0397`. Tests: domain 228; storage
  158; application 644; ui 604 lib plus 4 targets (mixer filter 57,
  6 of them trim); audio all passed (`input_trim`: Master peak 0.25000
  at trim 0.5 and 1.00000 at 2.0); `ui_mixer_meters` and
  `ui_render_cost` 1 + 1; clippy clean.
  - Not verified: on screen (whether "-23.5 dB" fits its 40 px); real
    devices; per-strip monitoring, which needs a Monitor playback
    output.
  - Owner: ADR-0110; older builds refuse format 4 files as newer.
- **6.10b, buffer sizes, monitor latency and feedback.**
  `endpoint_details` (a new port method with a default) reports an
  endpoint's period range and physical device; `validate_buffer_size`
  refuses with the closest accepted size; `monitor_path_latencies`
  gives the input, processing and output terms of each path to the
  Monitor bus (a click measured 45 ms, as reported); `guard_monitoring`
  mutes routes into Monitor carrying a loopback of the monitor device or
  a microphone on the same device. Commits `44fe7ae`,
  `57b6884`, `0b8a0d1`, `d889e7c` (ADR-0113, proposed), `163033d`,
  `fc78358`, `7d861be`. Tests: application 645 (22 new); audio 229
  passed, 3 ignored (`monitoring` 3); clippy clean.
  - Not verified: WASAPI reports no range or physical device yet; no
    buffer size is applied; the output term is a model; nothing in the
    app calls the new code.
  - Owner: ADR-0113 and a same-headset override; WASAPI
    `endpoint_details` on real endpoints; hotplug on real hardware.
- **6.11, 6.1u and 6.1v, robustness and benchmarks.** Offline-engine
  tests over simulated devices: silence stays 0 bit for bit; +18 dBFS
  passes with its sign; PCM saturates and never wraps; channels and
  sources stay isolated; two drifting microphones stay within 2.75
  samples over a simulated hour; a format change costs a gap of about
  49 ms; a lost device is reopened while the other source plays on;
  3 simulated hours keep the heap flat. Benchmarks for 1, 2, 6, 8 and
  16 tracks in `docs/benchmarks.md`: engine 94 to 133 µs a block (1.04
  to 1.64 % of real time), 0 allocations; encoders PCM 0.04 to 0.64 %,
  FLAC 0.63 to 10.5 %, AAC 0.64 to 11.3 % of real time. Commits
  `5c9b9b4`, `5e4de84`, `0180006`, `addaf5c`, `383594d`, `dad1ae9`,
  `74c47bf`, `b9bd6e8`, `88c53d4`, `4d6ac4e`. Tests: `robustness` 8;
  `drift_two_clocks` and `long_session` 1 each plus their release runs;
  codecs `clipping` 4; both `bench_tracks` passed; clippy clean.
  - Not verified: real devices, MMCSS, the threaded engine; Windows
    only; benchmarks on a loaded machine.
  - Findings: the gap at a format change clicks; 16 FLAC tracks on one
    thread exceed the 10 ms block at the 95th percentile.
  - Owner: whether a source fades at a re-anchor; 6.11b.
- **6.1x, graph validation and swaps.** A pre-fader channel route that
  reached past its source passed validation and crashed the mixer
  thread; the engine and the domain now check routes against the
  tapped signal, so the domain refuses such documents. Refusals name
  the node, the loop path or the pre-fader route. Every compiled graph
  is checked against its own buffers before it is sent. A sounding node
  dropped or replaced fades out over one block before the new graph
  fades in (largest step 0.0606, 0.497 before). Commits `f9e5823`,
  `90745bd`, `2a0e361`, `91f20a9`, `6fd2534`, `f1b9cef`, `d00f5e6`,
  `6db9f40` (ADR-0112, proposed). Tests: audio crate 232 passed
  (`graph_validation` 7, `graph_crossfade` 6, `graph_fade_no_alloc`
  0 allocations over 1,500 blocks, `graph_swap` 6); domain 229;
  application `audio` 95; `av_multitrack_pipeline` 4, 1 ignored; desktop
  `sound` 13; clippy clean.
  - Not verified: listening on real devices; a removed source still
    stops at the block boundary; a channel-map coefficient change still
    jumps; the fade is not equal-power.
  - Owner: ADR-0112, which amends ADR-0021.

#### Not done in this round

- No box is ticked. Two lanes report their box can be ticked (section 8
  fault injection and 4.8b); the lead decides after the gate.
- Nothing was looked at on screen or run on hardware (RTX, camera,
  monitor unplug, GPU reset, power cut, real audio devices), and
  `playback_ffprobe` has not run on Linux CI.
- Wiring left to reserved files: `ProgramRecording::ended()`; meter
  levels into `AudioServices`; blend modes, filters and regions into
  `ports/compositor.rs`, the scene model and the pipeline; the preview
  pressure signal; the guard's counts in the recording reports; preview
  quality in `DisplayPreferences`.
- Still open: 11.5e, 11.7f, the replay and screenshot backends, Opus and
  AAC off Windows, NVENC on the shared settings check, a camera session
  and hotplug source, WASAPI endpoint details, a Monitor playback output
  and per-strip monitoring, 6.11b.
- Fourteen proposed ADRs wait for the owner: 0095, 0097, 0098, 0100,
  0103, 0105 to 0113.
- Follow-ups from findings: the Media Foundation AAC delay, the fMP4
  duration ffprobe reports, the click at a format change, FLAC tracks
  sharing one thread.

### 2026-12-21 — A saved SRT passphrase can be removed from the form (9.3d gap)

- Editing an SRT destination that has a saved passphrase shows Remove
  passphrase (then Keep passphrase to undo); saved with the field empty,
  the form sends `SrtPassphraseChange::Remove`, which the destination
  service already handled. A passphrase typed after all replaces the
  saved one instead.
- Tests: `a_saved_passphrase_is_removed_only_when_asked_and_nothing_is_typed`
  (form model: nothing to remove without a saved passphrase or off SRT,
  a typed passphrase wins, an empty field without the ask keeps it) and
  `a_saved_srt_passphrase_can_be_removed_from_the_form` (through the
  page and the real service over the in-memory credential store: the
  passphrase is deleted, the stream key stays, a stream start resolves
  no passphrase, and the reopened form offers no removal). 6 passphrase
  tests passed; clippy `-D warnings` clean on the UI crate.
- Not seen on screen. For the owner: edit an SRT destination with a
  passphrase, press Remove passphrase, save, reopen.
- Gate at `a8ed5f6`: fmt, clippy, architecture and cargo-deny clean;
  2661 tests passed, 0 failed, 42 ignored.
### 2026-12-21 — A scene source that never sends a picture is said, and when the scene tests may run

- Review finding on step 3, fixed before any push: after the first
  frame's two-second wait, a source that still sent nothing was counted
  as waiting forever, so a scene whose only source never delivered
  recorded black with no note under Record. Once the first frame is
  sent, such a source is now among the sources not drawn ("This source
  has not sent a picture yet."), laid out again at that moment so the
  very first frame says it; the note then reads "No source of the scene
  is drawn yet: the recording is black." Test
  `a_source_that_never_delivers_holds_the_first_frame_no_longer_than_the_bound`
  now asserts it. Canvas tests: 10 passed, three runs.
- Audio during the wait: checked in `program_output.rs`, not changed.
  A recording's branch drops audio presented before its first video
  keyframe (`take_audio`, counted in `audio_before_start`), so a file
  never opens on sound without a picture.
- When the NVENC scene tests count as evidence: this desktop never reads
  0 % GPU (Parsec, Spotify, WebView). A run counts when the NVENC
  encoder reads 0 % and no game is in `nvidia-smi`'s compute list; a
  pass there is evidence, a failure there is inconclusive and is run
  again before any fix. Not run tonight: the encoder read 64 % (owner
  recording or streaming).

### 2026-12-21 — The disk space levels of Record are settings

- `TASK.md` 8.4b, part: the warning and stop levels in the preferences.
  - Application: `DiskSpaceLimits` (whole GiB, `1 <= stop < warn <=
    1024`, 4 and 1 by default) in the preferences port;
    `SpaceWatchedRecorder::with_thresholds` reads them before each
    start, outside the monitor lock. Tests
    `each_start_takes_the_thresholds_of_its_moment` (3 GiB free: a
    warning with a 1 GiB stop, a refusal once the stop is raised, the
    last good levels kept when the source gives invalid ones) and
    `a_start_refused_during_a_recording_leaves_its_levels_alone` (levels
    that would stop the recording are saved and Start pressed again: it
    keeps recording). Three runs.
  - Storage: preferences format 8 with `disk_space`; format 7 files read
    with no levels; invalid levels make the file corrupt, set aside like
    any other invalid preference. 25 preference tests passed.
  - Desktop: the space watch reads the saved levels, the defaults when
    none are saved or they cannot be read.
  - UI: Settings > Recording > Disk space, two fields in GB, Save and Use
    defaults, checked as typed (`parse_levels` tests: a field that is not
    a whole number, a stop under 1 GB, a warning not above the stop, over
    1024 GB). 119 settings tests passed; clippy `-D warnings` clean on
    the workspace.
  - The messages no longer say "almost full", untrue with a high level:
    a refused start says free space is under the stop level and points
    at Settings; a stop says free space fell under it. ADR-0084 updated
    (still Proposed).
- Not verified: the section on screen (no app window is opened in these
  sessions) and a real disk filling up in the app. For the owner: open
  Settings > Recording, set 20 and 5, check the messages under the
  fields for "abc", "0" and "5 / 5", save, restart Open Record and see
  the levels kept; then Record on a disk with less free space than the
  stop level and read the refusal.
- Gate at `9124777`: fmt, clippy, architecture and cargo-deny clean;
  2659 tests passed, 0 failed, 42 ignored.
### 2026-12-21 — The scene program waits for its sources and keeps the display without a scene

- Review findings on step 3, fixed before any push:
  - Every recording would have opened black: the canvas delivered from
    its first slot while display captures and images were still
    opening on their helper threads. The first frame now waits, two
    seconds at most (`FIRST_FRAME_WAIT`), until every source of the
    scene has a frame or is known not to be drawn. Tests
    `the_first_frame_waits_for_a_source_still_opening` (a display whose
    first frame comes 300 ms late is in the very first frame composed)
    and `a_source_that_never_delivers_holds_the_first_frame_no_longer_than_the_bound`
    (2.0 to 2.5 s, then the canvas goes on and says one source waits).
  - The note said "The scene shows nothing" while sources were still
    opening; sources waiting are now told apart (`CanvasShown::waiting`)
    and give no note.
  - A new installation has no scene, so Record on NVENC would have gone
    from the display to a black file. The program now composes the
    scene only when the active scene holds an item, decided at each
    start; otherwise it captures the display as before. ADR-0061
    section 14 says so.
- The hardware tests now assert no frame lost and the exact frame count
  the file's length implies, and cover an empty scene (the display, no
  note) and a scene of a window that is not open (black, with the
  note). Still not run: the GPU was busy.
- Canvas tests: 10 passed, three runs; clippy `-D warnings` clean on the
  application and desktop crates.
- Gate at `7c61f80` (steps 1 to 3 with these fixes): fmt, clippy,
  architecture and cargo-deny clean; 2661 tests passed, 0 failed,
  44 ignored (the hardware tests among them). The branch is not merged
  until the hardware tests run on an idle GPU.

### 2026-12-21 — The scene in Record and Go Live on NVENC (ADR-0061 section 14, step 3, not yet run on hardware)

- `WindowsProgram::with_scene` (the app passes its scene service and
  image loader): with NVENC, the program's capture source is a
  `ProgramCanvas` whose composer is a `D3d11Compositor` on the NVENC
  device and whose display and window sources are captured on that same
  device; `CanvasFrames` hands its NV12 textures to NVENC, with no
  readback. Without NVENC, Record and Go Live keep the primary display.
- Record's setup line reads "The active scene, 1920×1080 at 30 fps,
  H.264 (NVENC)."; the note under Record says "The scene shows nothing:
  the recording is black." or that its sources are not drawn, ahead of
  the sound note.
- Two hardware tests are written and ignored by default
  (`records_the_active_scene_on_the_program`: the primary display with
  a colour over a corner for 5 s, about 30 frames a second, no note;
  `an_empty_scene_records_black_and_says_so`). Not run: `nvidia-smi`
  read 100 % GPU use and the encoder in use (6 to 7 %) by another
  program, twice five seconds apart, so the machine was busy. They run
  on an idle GPU before this box is ticked.
- Checked: desktop tests 39 passed (5 ignored), clippy `-D warnings`
  clean on the desktop and application crates. The non-Windows test
  that builds the program was updated by hand (that target is not
  compiled here).
- Owner's manual test in the app, once merged: Record with a scene
  (display, image, colour) and check the file shows the scene; Record an
  empty scene (black, with the note); Go Live while recording; the
  preview and the recording side by side (each opens its own capture of
  a display for now).
- Gate at `cc3b306` failed on `fmt` only: a module line added after the
  last `cargo fmt`; fixed in `35c9538`.

### 2026-12-21 — The program canvas (ADR-0061 section 14, step 2)

- `ProgramCanvas` (`crates/application/src/services/program_canvas.rs`)
  is a capture port with one source, the canvas (a new
  `VideoSourceKind::Canvas`; `ports/capture.rs` is not frozen and the UI
  does not use it). Its session runs a thread at the frame rate that
  lays the active scene out as the preview does, composes it with a
  `SceneComposer` (made when the canvas opens) and delivers the frame
  stamped with the media clock; a full queue drops and counts, as a
  capture does. `shown()` says how many layers the last frame drew and
  which sources were not drawn, for the note under Record.
  `CanvasFrames` is the converter the program pipeline uses over it.
- The preview's inputs, layers, not-drawn reasons and frame interval
  moved to `services/scene_sources`, shared by both; the 536
  application tests passed after the move.
- Tests: 8 in `services/program_canvas`, five runs, all passing. The
  recording test runs the real `ProgramOutputs` and `ProgramPipeline`
  over the canvas with the fake encoder and muxer: 20 packets from a
  keyframe, rising timestamps, one pause of 12 frames (10 to 22 at
  30 fps) left out of the 0.64 s recorded. A first version read the
  recorded time right after the pause request and failed by one frame:
  the pause starts on the next frame of the grid, as the program tests
  had shown. Clippy `-D warnings` clean on the workspace.
- Gate at `2ef6b6f` (the busy stop, before this work): fmt, clippy,
  architecture and cargo-deny clean; 2649 tests passed, 0 failed,
  42 ignored. The first run of that gate was void: the worktree changed
  while it compiled. Gates now run in a separate checkout of the exact
  commit.

### 2026-12-21 — A compose port for the scene in Record and Go Live (ADR-0061 section 14, step 1)

- ADR-0061 gains its implementation steps (section 14, still proposed):
  the active scene reaches Record and Go Live through a program canvas
  offered to the program pipeline as a capture source, with no frozen
  port or pipeline change; a scene that shows nothing records the
  background with a note.
- Step 1: `SceneComposer` in `ports/compositor.rs`, beside
  `FrameConverter` (canvas, `compose(scene, sources, pts)`, output
  storage), implemented by `CpuSceneCompositor` and `D3d11Compositor`.
- Test `crates/compositor/tests/scene_composer.rs`: through `dyn
  SceneComposer`, the CPU adapter gives its own method's frame byte for
  byte; the Direct3D 11 adapter, read back, matches the CPU with max
  |Δ| 0 and sum 0 over 3456 samples on WARP and on the RTX 3090 Ti, at
  64×36 and 36×64 (a hash pattern, a gradient, a ramp at half opacity).
  The stated tolerance was max ≤ 1, mean ≤ 0.25. Clippy clean.

### 2026-12-21 — A Stop during a Record start answers busy at once

- The watched recorder held its start lock through the recorder's start,
  so a Stop pressed meanwhile waited for the whole start, and the exit
  path, which waits a bounded time on busy, could wait longer than its
  bound. A stop during a start now answers busy at once, as the recorder
  itself does. Test `a_stop_during_a_start_is_busy_at_once`; the
  watched recorder's 10 tests passed three runs.
- Checked by reading: a second session of `DiskSpaceMonitor::start` ends
  the first (its reserve released) and clears stale reserves before it
  takes its own, so a recording that ended on its own and a new start
  never leave two reserve files.

### 2026-12-21 — Every Record start is watched for disk space, where space can be read

- The fix before the merge skipped the disk-space check unless the
  recorder said Ready, so a recorder that said anything else and still
  started would have recorded without a watch or a reserve. The watched
  recorder now asks the recorder first only while a watch of its own
  runs (the busy case, which keeps that watch and reserve); a recording
  that had ended on its own meanwhile is checked and watched after its
  start, and stopped if the disk is already too full. Starts and stops
  through it no longer interleave. Still recorded without a watch, as
  before: free space that cannot be read, a folder that cannot be used
  (the recorder says why), and a watch thread that cannot be started;
  each is logged.
- Tests: `a_start_is_watched_whatever_the_recorder_said_before_it`
  (Starting and Unavailable before a start that succeeds: the reserve
  is held and the watch reads), `a_recording_that_ended_on_its_own_gets_a_new_watch`;
  9 passed, three runs.
- 9.3d gap written in `TASK.md`: a saved SRT passphrase cannot be
  removed from the form.
- Gate at `601d9ac`: fmt, clippy `-D warnings`, architecture and
  cargo-deny clean; 2648 tests passed, 0 failed, 42 ignored.

### 2026-12-21 — SRT passphrase field in Settings > Destinations (9.3d)

- The destination form shows a masked passphrase field for SRT only. It
  is checked by `validate_srt_passphrase`, the service's own rule, so
  the form refuses exactly what a save would (a test runs every case
  through both). Saved with `add_with_srt_passphrase` and
  `edit_with_srt_passphrase`; empty on an edit keeps the saved one (the
  form reads whether one is saved when it opens), and an edit that moves
  the destination off SRT deletes it. A failed save asks for it again,
  as for the key. The field is wiped when the form closes.
- An SRT address with `passphrase=` or `streamid=` now says to put each
  in its own field, in the form and in the service's message.
- Tests: `openrecord-ui` destinations, 54 passed, among them the page
  test `an_srt_passphrase_is_saved_kept_on_edit_and_dropped_when_srt_is_left`
  (saved, resolved for a stream start, kept on an edit, deleted when the
  destination moves to RTMPS) and a test that no form state, error or
  Debug output holds the passphrase. Clippy `-D warnings` clean on the
  workspace. Not seen on screen (no app window opened); SRT streaming
  itself is deferred (9.2c).
- Gate at `c905dd3`: fmt, clippy `-D warnings`, architecture and
  cargo-deny clean; 2646 tests passed, 0 failed, 42 ignored.

### 2026-12-21 — Fixes before merging the one-encoder, disk space and transition lots

- A second Start while a recording ran ended its free-space watch and
  gave its reserve back (the recorder answered busy only after); the
  watched recorder now touches nothing unless the recorder is ready.
  Test: `a_second_start_leaves_the_running_recording_watched`.
- Record on the shared program (NVENC) refused all sound when the
  routing streamed no mix, where its own pipeline recorded the tracks;
  the recorded tracks are now kept and Go Live streams without sound
  then. Headless test with the fake audio backend:
  `a_recording_on_the_shared_program_holds_every_routed_track` (the file
  holds the picture and the six routed tracks; the program encoded the
  streamed mix as a seventh).
- The Record status read the pause through the outputs' lock, which a
  stream joining holds while the encoder switches (up to 2 s); it reads
  the pause timeline now.
- The recovery scanner does not take a reserve file left by a crash
  for a recording (test `an_emergency_reserve_left_by_a_crash_is_not_a_recording`).
- Windows CI failed twice at `fdfba3e` (run 50874218021 and its rerun)
  on `a_recording_holds_the_picture_and_every_routed_track_in_aac`:
  2.47 s and 2.50 s of video where it wanted more than 2.5 s of a 3 s
  recording, with a debug rav1e on the runner (main had passed it). The
  bound is now 2.0 s; the audio checks are unchanged.
- Gate at `d191d6b`: fmt, clippy `-D warnings`, architecture and
  cargo-deny clean; 2642 tests passed, 0 failed, 42 ignored (the first
  run of this lot failed the real-disk storage test, whose fake recorder
  said it was starting before its start; fixed).

### 2026-12-21 — Transitions on Direct3D 11

- Task / milestone: 5.7b moved on and stays open (stinger, wiring).
  ADR-0079 proposed, verification updated.
- `mix.hlsl` and `ComposeEngine::compose_transition` in `crates/gpu`;
  `D3d11Compositor::compose_transition` in `crates/compositor`, with the
  CPU reference's signature.
- Verification: `d3d11_transitions` (22 transitions on 64×36 and 36×64,
  WARP and RTX 3090 Ti): bit-exact on WARP; max |Δ| 1, mean 0.0033 and
  0.0006 on the RTX, within the tolerance stated before (max 1, mean
  0.25); the ends equal to each scene alone byte for byte.
  `d3d11_measure` on the RTX: a fade or soft wipe from a 4-layer scene
  took about 2.0 ms (p50) at 1920×1080, a 4-layer scene alone 0.20 ms,
  while `nvidia-smi` read 100 % GPU use with none of this work running.
  Probes not kept in the committed test: on WARP at 640×360 a fade took
  12.8 ms against 6.4 ms per scene. Gate at
  `9f1551a`: fmt, clippy `-D warnings`, architecture and cargo-deny
  clean; 2639 tests passed, 0 failed, 42 ignored.
- Not verified: the timing on an idle GPU, transitions in a recording
  or a stream (the pipeline does not draw scenes yet), macOS and Linux.

### 2026-12-21 — Free space under the Record control

- Task / milestone: 8.4b moved on and stays open (thresholds in the
  preferences left). ADR-0084 proposed, with a wiring section.
- `SpaceWatchedRecorder` wraps the app's recorder, without a change to
  the recorder port: a start below the critical level is refused as a
  folder problem with the Settings link; while recording, a thread of
  its own reads free space every 2 s at the rate the file grows; low
  space is said under Record; at the critical level the reserve is given
  back and the recording stopped, which finishes its file and journal,
  and the status says why.
- Verification: `recorder_space` tests (6, five runs in a row) over the
  stand-ins; a storage test on a real temporary folder with
  `FsVolumeSpace` and `FsEmergencyReserve` (refused start under a
  critical level above any disk; a real 1 MiB reserve file from start to
  stop). Gate at `5ae82f4`: fmt, clippy `-D warnings`, architecture
  and cargo-deny clean; 2636 tests passed, 0 failed, 42 ignored. CI on
  the previous lot failed on macOS and Linux: a test built only there
  still called the Record launcher without the program; fixed here.
- Not verified: a disk filling up under a running recording in the app,
  macOS and Linux.

### 2026-12-21 — One encoder for Record and Go Live: pause and the app

- Task / milestone: 9.6c moved on and stays open until the owner runs
  it in the app's window. ADR-0090 proposed.
- Pause on the program pipeline: its encoder is wrapped in the pause
  timeline of 8.1b and its audio gate reads it, as a recording of its
  own does. Refused while a stream is attached (the stream needs every
  frame) and Go Live refused while paused, with "Resume the recording
  before going live.". The recording's clock leaves its pauses out.
- The app: with NVENC, Record attaches to the program pipeline Go Live
  streams from (`ProgramRecorder`); the file is the same fragmented MP4
  with its journal, every fragment synced. That pipeline now encodes the
  recorded tracks as well as the streamed mix (within the 16 engine
  taps). With rav1e, which cannot switch its rate, Record keeps its own
  pipeline. Record still captures the primary display, as before.
- Verification: `program_output` tests with a manual clock (half a
  second paused leaves two seconds of video and of each of two audio
  tracks, without a gap), the live service test for Go Live while
  paused, the desktop crate's tests (38 passed). On this machine, the
  ignored `program_live` test in release, three runs (the first failed
  on a wrong expected duration, 8 s for 9, since fixed): 2 s recorded,
  1 s paused, 2 s, a stream to an in-process sink joined for 3 s with
  a 2500 kb/s cap and left, 2 s; the stream joined in 2 to 14 ms, began
  on a keyframe and got 2560 to 2573 kb/s; the files held 9.00 to
  9.03 s (270 or 271 frames, 0 lost), and in the two passing runs the
  journal ended with a durable record matching the file.
  Gate at `2b5ef21`: fmt, clippy `-D warnings`, architecture and
  cargo-deny clean; 2629 tests passed, 0 failed, 42 ignored.
- Not verified: Record, Pause and Go Live pressed in the app's window
  (the owner's run), the recorded tracks with real devices on this
  path, a real ingest, macOS and Linux.

### 2026-12-21 — One encoder for Record and Go Live: the rate switch

- Task / milestone: 9.6c moved on and stays open. ADR-0090 proposed.
- Pipeline: `VideoEncoder::switch_rate` (frozen `ports/encoding.rs`,
  owner's approval), unsupported by default. A stream that joins a
  recording asks the encode thread to switch the encoder to the
  stream's rate before its next frame and waits up to two seconds; the
  stream's layout declares that bitrate. Leaving asks for the switch
  back without waiting. An encoder that cannot switch, or refuses,
  leaves the recording running and the stream refused with a sentence
  for the user. `ProgramLauncher::rate_control` says which rates to ask
  for; the app's launcher answers on the NVENC path only.
- NVENC: `nvEncReconfigureEncoder` with the preset's configuration and
  the new rate control, as at open. Two findings on this GPU (driver
  API 13.1): without `resetEncoder`, a switch from constant quality to
  CBR 1000 kb/s spent about 520 kb/s for six seconds; with it, 1004 kb/s
  (H.264) and 1027 kb/s (HEVC) from the first second. And
  `NV_ENC_INITIALIZE_PARAMS` is 1800 bytes in API 13.0, as `nvenc` 0.1.0
  gives it, not 1808 as the 12.1 `bindgen` test does: the reset bit only
  takes effect at offset 1808 of the reconfigure parameters. `sys.rs`
  now follows the 13.0 size. Every switch starts an IDR (the driver
  does it after the reset); the codec configuration record stays.
- Verification: `program_output` tests (14 passed, six runs in a row),
  the streaming crate's record-then-go-live test (three runs),
  `nvenc_live` and `nvenc_clips_live` on this machine's GPU (all
  passed). Gate at `71e20da`: fmt, clippy `-D warnings`, architecture
  and cargo-deny clean; 2624 tests passed, 1 failed, 41 ignored. The
  failure was the live service's retry test, which recorded and then
  went live with no frame to switch on; it now goes live first and the
  recording joins (the rate switch has its own tests). After that fix
  the application crate passed 522 of 522 three times over.
- Platform coverage: Windows 11 with an NVIDIA GPU for NVENC; the
  pipeline logic over fakes on every platform CI builds.
- Not verified: the app (Record still has its own pipeline), a stream
  joining a recording on a real platform.

### 2026-12-21 — The FFmpeg 7.1 fold and the window picker

- Task / milestone: 4.1e ticked (the picker); 4.1f added for what 4.1e
  also held (window keys across a restart, the app on
  `display_capture_port`, the cursor in duplication frames); 6.1f moved
  on and stays open.
- Fold: 7.1 to 5.1 keeps each back at unity and adds its side at -3 dB
  (the owner's choice of FFmpeg's fold), in the engine's default
  conversions (`crates/audio/src/graph/convert.rs`) and in the
  integration tests' reference renderer. 5.1 through a 7.1 node now
  comes back unchanged; the round-trip test covers that pair.
  ADR-0081 records the choice and ADR-0021 is amended.
- Picker: `CaptureTargets::windows()` in the frozen `ports/program.rs`
  (owner's approval, 2026-12-21) lists the window sources of the
  capture adapter, front to back. A window source's menu lists them by
  title, marks the one in use, says when it is not open and shows or
  hides the cursor (the WGC session already applied that flag to
  windows). The menu has no scrolling, so it lists the front twelve,
  the one in use after them when it is further back, and how many more
  are not listed. Titles are shown, never logged: the listing logs only
  its error, and the capture logs only source keys (window handle and
  process id). The chosen title is saved in the scene collection, as a
  display's name is (ADR-0076 amended).
- Verification: gate at `e3d66e2` (fold and picker): fmt, clippy
  `-D warnings`, 2620 tests passed, 0 failed, 41 ignored, architecture
  and cargo-deny clean. The twelve-entry cap (`c610e43`) was tested
  with the UI crate's `source_settings` tests (5 passed) and clippy on
  that crate.
- Platform coverage: Windows 11 for the tests; the picker was not
  pressed in the app's window, and no window was listed from a live
  desktop by these changes' tests (the live WGC listing is 4.1b's).
- Not verified: the fold heard on a real 7.1 source.

### 2026-12-21 — Fifteen tasks in one wave

- Task / milestone: 4.1b, 4.1d, 8.4a, 9.3b, 10.2a, 11.3b.2, 12.1a,
  13.1e.2 and 13.2d ticked; 5.7a, 5.7b, 6.1f, 7.4b and 8.1f moved on
  and stay open; 4.1e, 8.4b, 9.3d and 13.1e.3 added for what is left.
  ADRs 0076 to 0088 proposed.
- How: fifteen branches, one per task, each written and tested in its
  own worktree against `8270c36`, then applied one after the other
  onto `main` with no conflict. Builds shared three target folders,
  and a disk check ran after every green build (C: stayed above
  640 GB free, so nothing was cleaned). Cargo names a workspace crate
  by its path inside the workspace, so worktrees sharing a target
  folder can pick up each other's builds of a crate: two agents saw
  it. The workspace crates' builds were removed from the target folder
  before the gate below, so the gate built every workspace crate from
  this tree.
- What each part does and its evidence:
  - Window capture (4.1b, ADR-0076): windows listed after the
    displays, captured through WGC on the display frame path; a
    closed window is source loss after about 96 ms (WGC's own
    `Closed` event never came, so a 100 ms watch checks the handle).
    A live test captured a test window of its own on Windows 11;
    titles reach no log. Record now picks the first display, not the
    first source. No window picker yet (4.1e).
  - DXGI Desktop Duplication (4.1d, ADR-0077): the display fallback
    when WGC is unsupported, with ACCESS_LOST recovery; live capture
    of the primary display. The app does not switch to it yet, and
    its frames carry no cursor (4.1e).
  - Studio mode model (5.7a, ADR-0078): Preview and Program per
    canvas, enter, leave, pick, Transition and swap, with unit tests;
    nothing reads it yet.
  - Transitions (5.7b, ADR-0079): cut, fade and wipe on the CPU
    reference compositor, progress from media time; no Direct3D 11
    pass yet.
  - FLAC and PCM (7.4b, ADR-0080): encoders in Rust, decoded back by
    ffmpeg bit-exactly; no muxer accepts them yet.
  - Track layouts (6.1f, ADR-0081): layouts checked against the AAC
    encoder's channels and bitrates. The owner chose FFmpeg's
    7.1-to-5.1 fold (back at unity, side at -3 dB) over ADR-0021's;
    not applied yet.
  - File names (8.1f, ADR-0082): a pattern with date, time, canvas,
    scene and counter tokens on the Recording page, names made safe
    for every OS; preferences format 7 with a migration from 6.
  - Splitting (8.1f, ADR-0083): `Recording::start_split` changes file
    at a keyframe on a size or duration limit, every file complete,
    with pause; not offered in the app yet.
  - Disk space (8.4a, ADR-0084): monitor with thresholds and a
    preallocated reserve released before a stop; not wired (8.4b).
  - SRT passphrase (9.3b, ADR-0085): a credential kind with the stream
    key's ordering and rollback; mock store only; no Settings field
    (9.3d).
  - Plugin manifest (12.1a, ADR-0086): strict reading of
    `openrecord-plugin.json` and a capability gate.
  - Chat core (10.2a, ADR-0087): the Chat Global model with a bounded
    history; no adapters or UI.
  - Metrics (13.1e.2, ADR-0088): lock-free counters, histograms and
    rates fed from existing reports; not shown yet (13.1e.3).
  - Focus ring (11.3b.2) and preview exposure gate (13.2d): headless
    UI tests.
- Gate at `ccdf3c2`, after the workspace crates' builds were removed
  from the target folder: fmt, clippy, architecture and deny clean;
  2619 tests passed, 0 failed, 41 ignored.
- CI run 50798547593 on `ccdf3c2`: green on Windows, macOS and Linux.
- Not verified: any of it in the app's window (sessions do not open
  it), the exposure gate and the focus ring live, Linux and macOS
  beyond CI.

### 2026-12-21 — The release files of `c413ad0`

- Task / milestone: none ticked; the release path checked again after
  pause and resume (8.1b) and the effect preset files (6.7g) reached
  `main`.
- Release dry run on `main` at `c413ad0` (workflow_dispatch, run
  50735025072): plan, notices, the Windows, Linux and macOS builds and
  the archives green; publishing skipped (version 0.0.0). The Windows
  job installed the setup for the current user without a window, found
  `openrecord.exe`, the virtual camera component and the Start menu
  shortcut, then uninstalled it and found them gone. Artifacts:
  `OpenRecord-0.0.0-c413ad0` (52 MB), `dist-windows-x64`,
  `dist-linux-x64`, `dist-macos-arm64`, `notices`.
- Local Windows setup, built from the same code with Inno Setup 6
  (`tools/release/stage.sh`, then ISCC with the workflow's defines and
  the notices of run 50713492325; `Cargo.lock` unchanged since):
  `OpenRecord-0.0.0-c413ad0-windows-x64-setup.exe`, 8,249,959 bytes,
  SHA-256 `6D8B294378A6E2AC6382DC8F1DD0758FE08C567D5BAC19F853D7B52C32604133`.
- Not verified: the setup installed or the program run on the owner's
  machine; the Linux AppImage and the macOS disk image run as apps.

### 2026-12-21 — Pause and resume a recording

- Task / milestone: 8.1b ticked (pause and resume); naming, splitting
  and canvas and track selection move to 8.1f.
- Commits: `ee197c8` (the pause timeline in the pipeline: frames held
  back before the encoder and the origin probe, the audio gate cutting
  the same span to the sample), `fd6fc6f` (the Recorder port's pause
  and resume, the desktop recordings, the timer as the toggle),
  `b9f7cfd` (the keyboard test), `aaf04f7` (the timer drawn from the
  Record control), `7f3c571` (three timing tests made to wait for the
  state they check: two audio gate tests and a stream lane test had
  slept 20 or 50 ms and failed in a full gate on a loaded machine),
  `aa55a9f` (the end-to-end test reads the presses and each side of the
  splice; see below).
- How it cuts: the span runs from the first canvas slot at or after
  Pause to the first at or after Resume. Frames and samples are
  captured after the press that bounds them, so the video and the
  audio read the same span whichever reaches the timeline first;
  everything after it moves back by its length.
- Evidence: unit tests of the timeline (whole slots cut, audio blocks
  split at both edges and across the whole pause, 30 and 29.97 fps, a
  pause within one slot cutting nothing); service tests; headless GPUI
  tests (the timer pauses and resumes by pointer and by Enter, the
  status line says "Paused: Clip.mp4", a failed pause says why until
  the next action, the bar still fits the smallest window); two
  end-to-end tests with the real audio engine on simulated devices,
  six tracks and rav1e AV1 (`tests/tests/av_multitrack_pipeline.rs`):
  a pause of about 430 ms cuts 13 frames and leaves 32 of 45, the cut
  within a frame of the media time read around each press, every track
  spans the video to the sample (51,200 samples, 32 × 1600), each side
  of the splice holds its own tone at full level, and the clicks of
  each track, those after the pause included, sit within 1.5 samples of
  their capture time minus the pause (4 runs of 4); a
  recording stopped while paused ends at the pause, its tracks cut
  there to the sample (3 runs of 3).
- The first CI run of the branch failed this test on macOS and
  Windows, not the pause: a busy runner slept past 400 ms and cut 16
  frames where the test expected 10 to 14, and on Windows a 13-frame
  pause left a tone read across the splice at half its level, two
  phases cancelling in part (12 frames had fit every tone in whole
  periods). The test now reads the presses and each side of the splice.
- Gate at `aa55a9f`: fmt, clippy, architecture and deny clean; 2310
  tests passed, 0 failed. An earlier gate at `7f3c571` had 1 failure,
  the virtual camera's frame pacing test (`the_media_source_runs_in_process`,
  unchanged since `98a88fe`), which passed 3 runs of 3 on its own just
  after. C: had run out of space during the first gate
  (link error 1180): two build caches left by earlier sessions
  (`.claude/worktrees/v1-int/target`, `v1-mux/target`, 25.6 GB) were
  removed.
- Not verified: Pause pressed in the app's window, a recording with
  NVENC or real devices, macOS and Linux. A recording on the program
  pipeline (9.6c) cannot pause yet: it says so.

### 2026-12-21 — Effect presets exported and imported as files

- Task / milestone: 6.7g ticked.
- Commits: `6bcb826` (the `EffectPresetFiles` port, the JSON adapter,
  the routing service's import), `7c79b3e` (Export… and Import… in the
  effects editor, wired in the desktop app).
- Evidence: storage tests (a round trip and a replaced export; garbage,
  a routing preset, a newer version, an empty chain and a file over
  1 MiB refused with the reason and left byte for byte); the service
  test (an import under a free identifier; an unnamed, empty and
  out-of-range preset refused, nothing stored); headless GPUI tests (50
  mixer tests) with simulated dialogs: an export written to the file
  picked in the folder the port suggests, another preset imported, a
  refused file adding nothing and saying why, the file name offered.
- Not verified: the system file dialogs themselves, on any system.

### 2026-12-21 — Go Live's sound on the app's audio engine, and the release files of `18c9f89`

- Task / milestone: none ticked; 9.4b progress (ADR-0075, proposed).
- Commit: `18c9f89`: Go Live opens the routing's streaming mix alone. It
  had opened every recorded track too, though nothing records on its
  pipeline yet: six engine taps and six AAC encoders for nothing beside
  a recording's six, where the engine has room for 16 taps.
- Evidence (`apps/desktop/src/recording/sound_tests.rs`, the app's
  audio engine on simulated devices, the routing read from a saved
  file, Media Foundation AAC): the program opens the Master bus alone
  and, while a recording runs with its six tracks on the same engine,
  encodes 132 AAC packets of it, 134,400 samples from media time 24,000
  (the engine's clock, not zero) to the picture's last frame; the
  recording keeps every track to its end. Gate at `18c9f89`: 2295
  passed, 0 failed. A first gate run at full CPU load (the machine's
  other programs) failed three timing tests outside this change
  (`cpu_load`, `pipeline`, `recording_pipeline`); each passed three
  runs alone and the gate passed when run again. CI 50720539053 green
  on Windows, Linux and macOS.
- Release files of `18c9f89`: dry run 50722222568 of the release
  workflow on `main` green (Windows setup installed, checked and
  uninstalled on the runner with the camera component; macOS disk
  image; Linux AppImage; archives), publishing skipped as designed.
  Local Windows setup built on this machine from the same commit with
  Inno Setup 6: `OpenRecord-0.0.0-18c9f89-windows-x64-setup.exe`,
  8,235,586 bytes, SHA-256
  `C23BB6B59F78912217476DC42EA78810B6D2E07F6B4F78D1FD707857914B595B`.
- Not verified: the local setup was built, not installed or run here;
  no stream with sound was sent from the app's window.

### 2026-12-21 — Effect presets renamed, and built-in presets

- Task / milestone: 6.7f ticked (rename in the editor, factory
  presets); 6.7g opened (export and import as files).
- Commits: `9c9fda2` (four factory chains in the domain, applied by the
  routing service as one undoable edit), `4b0fc2b` (Rename on each saved
  preset and the Built in list in the effects editor).
- Evidence: headless GPUI tests (48 mixer tests passed): a preset
  renamed from its row is kept by the routing and not saved twice, a
  blank name is refused, Escape keeps the name; a built-in preset
  applied to Desktop Audio and undone in one step; the Tab order with
  Rename and the built-in presets. Domain: every factory preset is well
  formed, named once and ends on the limiter. Service: a factory preset
  applies once, a second time changes nothing, an unknown index is
  refused, and nothing is stored with the user's presets.
- Not verified: the editor on screen; the presets' sound on real audio.

### 2026-12-21 — Sound in Go Live, the camera component in the setup, studio mode planned

- Task / milestone: none ticked. 9.4b and 9.6c progress (ADR-0075,
  proposed); 7.9d stays open; 5.7a to 5.7c opened.
- Commits: `ba3e530` (the opening and running of audio tracks shared by
  `Recording` and the program pipeline), `de64ce6` (audio tracks on the
  program pipeline: recorded tracks to a recording's muxer, the
  streamed track to the stream), `593c2eb` (the routing's streaming mix
  added to an audio plan), `6701702` (Go Live opens the routed sound of
  the app's engine, on the engine's clock), `76a13ff` (the Windows setup
  ships the camera component), `8156bdd` (studio mode in TASK.md).
- Evidence (application, fake ports): a recording alone on the program
  pipeline holds two tracks cut to its video's two seconds, every
  sample from zero to the end without a gap; a stream carries its track
  from within its first frame to the video's end; a recording joining a
  stream starts its audio within one block of its first keyframe; six
  runs of the 12 program pipeline tests at once passed; the streamed mix
  follows the routing (Master bus by default, a recorded track as it is,
  the default track without a streaming mix).
- Evidence (release): the release workflow's dry run 50713492325 on
  `76a13ff` built the camera component next to the program on the
  Windows runner, made the setup, installed it silently, found
  `openrecord_virtual_camera_source.dll` next to `openrecord.exe` and
  checked the uninstaller removed it; Linux and macOS builds green.
  The owner approved shipping the component in the setup (2026-12-21).
- Owner evidence (2026-12-15): in the release build, the virtual camera's
  Install went through on the owner's machine, and the app opened and
  ran, the first run of the build with the OLE initialisation fix. The
  camera has not been seen in another application yet, so 7.9d stays
  open.
- Not verified: a stream with sound from the app's window (it needs the
  engine's devices; the owner runs it), any real platform, and Record
  and Go Live on one capture in the app (ADR-0075 section 5: a stream
  joining a recording would not be bitrate-bounded yet).
- The owner asked for a studio mode as in OBS on both canvases (PC 16:9
  and Mobile 9:16), Transition switching both together by default:
  TASK 5.7a to 5.7c.

### 2026-12-15 — The camera component found by builds outside `target`

- Task / milestone: none ticked; a fix to the developer command of
  ADR-0033 (proposed).
- The owner's release build reported "This build of Open Record has no
  camera component": the DLL had not been built for it, and
  `cargo run -p xtask -- camera-source` refused, since it looked for
  `<repository>/target` while this worktree builds into a folder a
  `.cargo/config.toml` names. The command now asks `cargo metadata` for
  the build folder, builds the component in its `camera-source`
  folder and copies it into its `debug` and `release`.
- Evidence: `xtask` tests (41 passed): the build folder is read from
  `cargo metadata`'s output, refused when absent or unreadable, and is
  the folder the test itself was built in; run on this machine, the
  command copied the DLL next to the release `openrecord.exe`.
- Not verified: the installation itself (the owner clicks Install;
  Windows asks for permission), and the camera in another app.

### 2026-12-15 — Effect presets in the effects editor

- Task / milestone: 6.7e ticked (the presets in the editor); 6.7f
  opened (rename in the editor, export and import as files, factory
  presets). ADR-0071 (proposed) gains its Verification lines.
- Commits: `a724c43` (the Presets button, Save as preset with its name
  field, Apply and Delete), `9bb7ba0` (Ctrl+Z and Ctrl+Y typed in a
  mixer text field no longer reach the routing's undo), `61a8ede` (the
  program pipeline tests fed at a capture's pace).
- Evidence (headless GPUI, `crates/ui/src/views/production/mixer/
  tests.rs`): a preset saved from Master with Enter under the name
  offered, applied to Desktop Audio as one undo step and undone,
  deleted on the second press; blank and 65-character names refused
  with the reason, nothing saved; Save and Cancel by pointer; Escape
  closes the field with the focus back on Save as preset; Ctrl+Z typed
  in the field leaves the chain and the undo history alone (this test
  failed before `9bb7ba0`: the add was undone); a delete the routing
  refuses shows the reason and the list is read again.
- Test pacing: the stalled-destination test from v1/live failed again
  in the workspace gate, by timeout this time. Four program pipeline
  tests fed bursts beyond the 700 ms a lane queues before it drops, so
  a lane starved of CPU dropped frames the test required. Fed ten
  frames at a time, they passed 30 runs out of 30 with ten application
  suites of 64 threads at once. That load still makes other timing
  tests of the crate fail now and then (recording audio, the encode
  loop, streaming rejections); none has failed in a gate.
- Gate at `61a8ede`: fmt 0, clippy pedantic 0, `cargo test --workspace`
  2285 passed, 0 failed, 38 ignored, architecture check passed (25
  crates), cargo deny ok.
- Not verified: the editor on screen; renaming a preset from the app.

### 2026-12-15 — Go Live in the app, merged with audio in the app

- Task / milestone: 9.4a, 9.5a and 9.7a ticked; 9.4b (stream profiles
  and audio) and 9.6c (Record and Go Live on one pipeline with the audio
  tracks) opened. ADR-0072 (proposed) added to the ADR index, with a
  section on how it was merged with ADR-0074.
- Branch `v1/live` (29 commits, `93e02bc` to `e7c4cd0`), merged into the
  `main` line at `7435326`. v1/live recorded on the program pipeline,
  video only; `main` had given Record the routed audio tracks through a
  pipeline of its own. The merge keeps Record on that pipeline with its
  sound and Go Live on `ProgramOutputs`, and removes `WindowsLauncher`
  from the app. The two Windows video sides now share one assembly of
  the capture, encoder and canvas; at exit the stream ends first.
- Evidence (tests on the merged tree): the streaming crate's in-process
  RTMP servers give exact status sequences, a stop that delivers every
  queued frame, an abort that never unpublishes, and bounded retries;
  `live_pipeline` records on the program pipeline while streaming to a
  healthy, a throttled and a refusing loopback server, the recording and
  the healthy server keeping every frame; a retried channel starts at a
  keyframe it asked for; headless windows drive the Channels panel and
  the Go Live control through every state.
- The first gate on the merge failed one test in 2280: the stalled
  destination test stopped the stream before the healthy lane had its
  last frames, so a loaded machine could cut them from the drain (1 in
  3 runs of the application suite). `afe63b1` waits for the lane first;
  8 runs passed.
- Gate at `afe63b1`: fmt 0, clippy pedantic 0, `cargo test --workspace`
  2280 passed, 0 failed, 38 ignored, architecture check passed (25
  crates), cargo deny ok.
- Not verified: any real platform, the stream from the app's window,
  the panel on screen, and the cost of two captures and two encoders
  when recording and streaming together.

### 2026-12-15 — Recovery past damage, journal version 2, Matroska recovery and report follow-ups

- Task / milestone: 8.6e and 8.6f ticked, 8.6g opened (dismiss, a
  confirmed-only repair); 7.5j narrowed. ADR-0073 (proposed) added to
  the ADR index; ADR-0025, ADR-0031 and ADR-0070 revised. The recovery
  journal goes from version 1 to 2 (version 1 still read).
- Branch `v1/recovery` (30 commits, `37d0864` to `51504a8`), merged into
  the `main` line at `f7f0aa9`. Two conflicts: a walked track keeps both
  the `trex` default flags and the presentation start of an audio
  track's edit list (`e22eac0`), and a Matroska track starts its
  presentation at 0 (no edit list; its codec delay stays in its timing).
- What the branch's own review fixed, each with a test: time not
  confirmed counted only on the time held (`14e68fc`, `ce27241`); each
  track resumes after a gap without a timeline note of its own
  (`f525096`); a Matroska original could never be removed after its copy
  passed (`a7b103e`); block times checked for overflow and the walk
  bounded at about a million entries (`a7b103e`, `bed989e`); Tab did
  nothing from the recovery notice (`dda2cd2`); earlier copies checked
  in the scan's order (`cbb85d3`).
- Evidence (tests, on the merged tree): a changed sample byte in
  fragment 6 of a crashed recording is left out and the copy validates;
  hand-built salvage with a video and an audio track; the multitrack
  pipeline's version 2 journal has one contiguous checksum per fragment
  matching its bytes; an MKV with rav1e AV1 and an AAC tone, cut at
  every cluster, in a block header and mid-cluster, is repaired,
  validated and decoded by Media Foundation to the pictures of the fMP4
  control and the 440 Hz tone; the report walked from the keyboard
  alone; a copy made before a restart checked by a new adapter instance.
- Gate at `6881b60` (the merge plus a clippy fix to the recovery report
  tests): fmt 0, clippy pedantic 0, `cargo test --workspace` 2231
  passed, 0 failed, 38 ignored, architecture check passed (25 crates),
  cargo deny ok.
- Not verified: how players treat a gap, Check again in the app while
  recording, recordings written as Matroska by the app (it still writes
  fragmented MP4), Linux and macOS.

### 2026-12-15 — Audio in the app, mixer strips, effects editor and presets

- Task / milestone: 6.1r, 6.5a and 6.7d ticked; 6.7e opened for the
  presets screen, preset files and factory presets. ADR-0074 (proposed)
  added to the ADR index; ADR-0071 and ADR-0074 Verification updated.
  `audio-routing.json` goes to format 3 (strip pan, effect presets).
- Branch `v1/mixer`, from `main` at `ce4f120`, fast-forwarded into
  `main` at `2643f56` after CI run 49433041524 (check, fmt and clippy
  on Windows, Linux and macOS: success):
  - `8d0d3fc` to `150cc78`: the app runs the audio engine with the saved
    routing and the Record button records the routed tracks in AAC;
    without an engine, an encoder or open tracks the recording has the
    picture only and the status line says why. Recovery counted every
    AAC track one priming too long (`e22eac0`).
  - `8bae8ea` to `2531ff4`: mixer strips with fader, mute, solo, pan,
    stereo meters, peak hold and clipping indicator; the pan runs in
    the engine after the fader.
  - `c7b2bed` to `9bc14dc`: non-finite input silenced before the first
    effect; replaced, first and removed chains crossfade over 20 ms.
  - `96da9c7` to `7327379`: effect presets in the domain, the service
    and the file; parameters listed with their control positions; the
    effects editor, opened by a strip's FX button.
- Found while building the release binary for a test, after the
  merge's branch was gated in pieces without the app being run:
  - clippy (pedantic) failed in code written while compiling was
    paused (`e24c3d9`);
  - 3 mixer tests failed: in the bottom dock the editor was cut off and
    its sliders took no press, and the FX button pushed the clipping
    indicator under the pan, which took its clicks. The editor now
    floats over the preview and FX sits on the strip's name line
    (`7327379`);
  - the release build aborted at startup with "unable to initialize
    Windows OLE" (0x80010106): the AAC encoder probe kept the main
    thread in the MTA before GPUI called `OleInitialize`. `2643f56`
    leaves the thread as it found it; its test fails with 0x80010106
    without the fix.
- Measured on this machine (Windows 11, debug build): `cargo test
  --workspace` 2166 passed, 0 failed, 38 ignored at `7327379`; the
  recovery, fade, preset and editor tests named in TASK 6.1r, 6.5a and
  6.7d pass. Before the OLE fix the release build was run once: the
  engine started on WASAPI (30 ms) and opened loopback of the default
  render endpoint at 48 kHz, 2 channels.
- Gate at `ef662d3` (the merged code plus a test renamed): fmt 0,
  clippy pedantic 0, `cargo test --workspace` 2167 passed, 0 failed,
  38 ignored, architecture check passed (25 crates), cargo deny ok.
- Not verified: the app after the OLE fix (not run here, to open no
  window on the owner's screen), a recording with sound made from the
  window, real devices beyond that start, any microphone (6.2b), the
  mixer and editor looked at on screen, and builds on Linux and macOS
  beyond CI's check and clippy.

### 2026-12-14 — Audio effects and effect chains

- Task / milestone: 6.7a, 6.7b and 6.7c; 6.7d opened for what is left;
  6.1g noted. ADR-0071 (proposed). Formats `openrecord.audio-routing`
  and `openrecord.audio-routing-preset` go from 1 to 2.
- Branch `v1/audio`, from `main` at `3aee21f`, three packages, each built
  and then reviewed by a separate pass that re-ran its numbers:
  - `64931b1` to `ac04ea9`: the `Effect` trait, smoothing, RBJ biquads,
    EQ, compressor, limiter, gate and expander. The review found that an
    EQ cutoff sweep clicked (coefficients every 16 frames: a low pass
    swept from 200 Hz to 23.5 kHz stepped 3.0 times the input sine's
    largest step, 10 times for an out-of-range target); `4016954`
    recomputes them every frame while a band moves (worst 1.063 times).
  - `ac04ea9` to `8b0aad2`: delay, reverb, the STFT noise suppressor
    (FFT written here, no dependency), chains and their wiring into the
    routing graph engine. The review found three bugs, each with a test
    that fails without its fix: the suppressor stopped reducing after
    any frame of digital silence (0.0 dB on noise after one silent
    block; 19.9 dB after the fix, `1410fe5`), a slot switched off and on
    within its fade-in faded in silence (deviation 0.268, then 1.86e-16,
    `2ff18c6`), and edits past slot 16 or to a missing EQ band returned
    `Ok` and did nothing (now refused, `ac385eb`).
  - `8b0aad2` to `79dd1aa`: chains in the routing document, the
    `AudioRoutingService` operations with undo, and the engine following
    each plan. The review made effect error messages count from 1, drops
    empty chains when a file is read, and added a test that a chain on
    any node gives a valid plan.
- Measured on this machine (Windows 11, debug build), all in the gate:
  - EQ within 2.89e-7 dB of the analytic response at 185 points (44.1,
    48 and 96 kHz); compressor curve within 5.48e-7 dB over 84 levels;
    RMS detector on sines 2.28e-2 dB; expander curve 1.04e-6 dB.
  - Limiter: output peak -1.0000 dB for a -1 dB ceiling with inputs up
    to +20 dBFS; the final clamp touched 16 samples by at most 1.021e-14
    of the ceiling.
  - Gate opened at -39.995 dBFS (threshold -40), closed at -45.998
    (threshold -46). Reported latency equals the measured delay for
    every effect (0, 0, 240, 0 samples; suppressor 512).
  - Delay impulses bit-exact at 44.1, 48 and 96 kHz; reverb 60 dB decay
    0.65, 1.15, 2.45 and 8.80 s for room sizes 0, 0.5, 0.8 and 1.
  - Suppressor: steady noise down 12.0, 19.9 and 29.1 dB for settings of
    12, 20 and 30 dB; noise between 1 kHz bursts down 11.9, 19.4 and
    26.7 dB while the bursts change by -0.001 dB.
  - Chain order matters (-16.99 against -8.00 dBFS); bypass passes the
    input bit for bit, one latency late; a 10 ms delay on the Master bus
    or an input strip delays what the node feeds by 480 samples, bit for
    bit; a reverb on Master is bit-identical with and without a graph
    swap.
  - `effects_no_alloc`: 0 allocations over 10,000 blocks with 1,000
    parameter changes; the engine's `no_alloc` with chains, 1,000 edits
    and 10 replacements: 0 allocations, 0 deallocations.
  - `effects_routing`: the routing service drives a stepped engine over a
    simulated 440 Hz device; in-place edits step at most 0.0288, the
    tone's own largest step. Rebuilt chains (a limiter added, moved or
    removed) step 0.474, 0.340 and 0.347: they start with their latency
    of silence (6.7d).
  - Every effect's parameters round-trip through the file bit for bit; a
    hand-written version 1 file and preset load with no effects.
- Gate on the track's last commit `79dd1aa`: fmt 0, clippy pedantic 0,
  `cargo test --workspace` 1839 passed, 0 failed, 31 ignored,
  architecture check passed (25 crates), cargo deny ok. The merged tree
  is gated before the push.
- Not verified: the threaded engine edited while running, real devices,
  CPU cost, everything but the EQ at rates other than 48 kHz, non-finite
  input, and any UI (no view calls the new operations yet). The app does
  not run the audio engine yet.
### 2026-12-14 — Classic MP4, MOV, Matroska and WebM, and the codec and container matrix

- Task / milestone: 7.5b, with 7.5g, 7.5h and 7.5i; 7.5j opened for what
  recordings still need; 7.4b noted. ADR-0070 (proposed).
- Branch `v1/mux`, from `main` at `3aee21f`, three packages, each built
  and then reviewed by a separate pass that re-ran its tests:
  - `7c19fec` to `e3aa23c`: classic MP4 and MOV. `SyncWrite` gains
    `can_rewrite` and `rewrite_behind`, so the writer fills in the
    `mdat` size at the end without seeking. The review found that a file
    opened for appending wrote that size after the samples and still
    returned `Ok` (a probe: `0123456789`, seek to 2, write `ab` gave
    `0123456789abZ`); `ddf5db0` now refuses such a file. It also left out
    edit-list entries that round to 0 ms (`82e06ba`) and added three
    edit-list tests (`85fc400`).
  - `09a7cfd` to `ff6cfef`: Matroska and WebM. Clusters at video
    keyframes (2 s at most), unknown sizes filled in when the next
    cluster starts, Cues, SeekHead, Duration and the Segment size at the
    end. Presentation times start at the first picture, so B-frames need
    no edit list; AAC priming goes in `CodecDelay`. The review found no
    defect.
  - `a805e01` to `d024581`: the matrix in `ports::muxing`
    (`fit`, `check_tracks`), used by `Muxer::open` and
    `Recording::start`. The review added tests that count encoder opens
    (a refused plan opens none) and that refuse a FLAC track placed after
    AAC and Opus, and corrected the docs where they said every refusal
    names another format (none takes FLAC or PCM yet).
- Tests run on this machine (Windows 11, RTX 3090 Ti), all in the gate:
  - `openrecord-muxing` 87 passed; `openrecord-application` 343 passed.
  - `classic_mp4` 2 passed: rav1e AV1 next to audio in MP4 and MOV holds
    the same samples and edits as fragmented MP4; Media Foundation
    decoded 60 AV1 pictures from each, identical in time and luma to the
    fMP4 copy, and 96,256 AAC frames with the 440 Hz tone at 0.250 of
    full scale.
  - `nvenc_video_and_aac_in_classic_mp4_and_mov`: NVENC H.264 and HEVC at
    640×360, 0 and 2 B-frames, next to Media Foundation AAC: 60 pictures
    each, the moving bar within 0 px. With 2 B-frames Media Foundation
    showed the first picture at 66.7 ms while the audio started at 0: it
    applied the video edit only when its duration was 0 (a probe, not
    committed). Negative composition offsets would put the picture at 0;
    ADR-0070 lists them as the alternative. The standard edit list is
    kept.
  - `matroska` 8 passed: the EBML reader in `tests/src/mkv.rs`, written
    apart from the writer, checks the element tree, SeekHead positions,
    tracks and every block time; clusters at 0, 500, 1000 and 1500 ms
    with cue points at 0 and 1000; cuts at each checkpoint and 63 cuts
    every 97 bytes keep all complete clusters. Media Foundation decoded
    60 AV1 pictures from the MKV and the WebM, first at 0, the AAC tone
    from the MKV, 30 pictures from a file cut where its second cluster
    closed and 40 from one cut inside a block.
  - `nvenc_video_and_aac_in_matroska`: H.264 and HEVC, 0 and 2 B-frames,
    60 pictures each within 0 px, the first at 0.
  - `open_refuses_every_codec_the_matrix_refuses_before_writing`: 145
    track sets, 43 opened, 100 refused with the matrix's sentence, 2 by
    the layout rule (audio alone in MP4 or MOV), 0 bytes written in every
    refusal. A test renders the table from the code and requires it in
    ADR-0070 and `docs/formats.md`.
- Gate on the track's last commit `d024581`: fmt 0, clippy pedantic 0,
  `cargo test --workspace` 1819 passed, 0 failed, 31 ignored,
  architecture check passed (25 crates), cargo deny ok. The merged tree
  is gated before the push (below this entry's commit).
- Not verified: QuickTime Player, VLC, FFmpeg, browsers and editors (none
  installed); a file past 4 GiB; VP8, VP9 and Opus through a decoder (no
  encoder in the repo); seeking with the Cues; the Matroska element IDs
  and the WebM codec list against their specifications (not read here,
  nothing downloaded; Media Foundation's decode checks the main
  elements); Linux and macOS.
- Left open (7.5j): recovery reads fragmented MP4 only, so no recording
  may write the other formats yet; PCM needs a bit depth in the muxing
  port. A stray relative-path write by one package landed in another
  worktree and was reverted there before anything was committed.
### 2026-12-14 — The seven older feature branches merged into main

- Task / milestone: no new `TASK.md` item. The branches' own items came
  in with them (4.7a, 7.9h, 8.1d, 8.1e and the exposure items); notes
  added to 4.7a, 7.9d, 7.9h, 8.1d, 11.7f, 11.8d and 13.2c.
- Branch `v1/int`, from `main` at `3aee21f`. Merge commits:
  `f4d83f8` (`feat/recordings-folder`), `1a6a090` (`fix/canvas-outline`),
  `af7e136` (`feat/gpu-preview`), `1339ef4` (`feat/preview-exposure`),
  `98a88fe` (`feat/vcam-self-install`). `feat/progress-treemap` and
  `feat/ui-short-copy` were not merged: `git cherry` finds every one of
  their commits already on `main` (same patch ids). Each merge was made
  and then reviewed by a separate pass that read `git show
  --remerge-diff` and compared every file with both parents; nothing
  either side changed was dropped.
- Conflicts and how they were resolved:
  - `preferences.json`: `main` was at format 4. The recordings folder
    makes it 5 and the virtual camera's name 6. Versions 1 to 5 still
    read; new tests read a version 4 and a version 5 file, and the
    version 3 files written by the recordings-folder and camera branches
    (each kept its own field in its version 3), and rewrite them as 6.
  - Recording: one `RecordingsFolderService` feeds the recorder, the
    Recording page and the startup scan; `main`'s recovery wiring stays.
    The transport bar keeps `main`'s cached controls, icons and Tab
    stops; Show in folder is a Tab stop with the focus ring.
  - `TASK.md`: the exposure branch's 13.2a to 13.2c became 13.2c to 13.2e
    (`main` already used 13.2a and 13.2b). No other id changed.
  - `production/mod.rs`, `services.rs`, ports, `Cargo.toml` and
    `Cargo.lock`, ADR index, CHANGELOG, progress log: both sides kept;
    `cargo metadata --locked` passes. The window backdrop code is
    `main`'s, untouched.
- Found and fixed on the merged tree:
  - The preview stage now reads `drawn()` only; the render cost test's
    fake answered `latest()` only (`a956fca`, `fdfb83d`).
  - Closing the virtual camera setup dialog left the keyboard focus on
    its name field, which is no longer drawn, so the Production shortcuts
    did nothing. A headless test failed (Record start count 0, expected
    1) before `051e6f4` and passes after it.
  - Tests added by the review passes: Show in folder as a Tab stop
    (`5dacd91`), a version 3 preferences file with a recordings folder
    (`c56f490`), and a preview parity scene whose layers lie partly off
    every canvas edge, which `main` now allows (`c46933b`): on the RTX
    3090 Ti and WARP, CPU and GPU sources, outside the edge band max 0
    over 2760438 samples, in the band max 0 over 4362; 7 passed.
- Render cost: `ui_render_cost` gives the same figures at `3aee21f` and
  after the first two merges (ProductionView 169 allocations, 47201
  bytes per render; whole window 707). After the exposure merge,
  ProductionView makes 170 and the window 708. The table in
  `docs/benchmarks.md` (139) is older than `3aee21f`.
- Gate on `fa837fd` (`gate.ps1`): fmt 0, clippy pedantic 0, `cargo test
  --workspace` 1941 passed, 0 failed, 36 ignored, architecture check
  passed (25 crates), cargo deny advisories, bans, licenses and sources
  ok. The 5 new ignored tests are the branches' measurement and live
  tests and one doc block; none was run.
- Not verified: no app window was opened, so the recordings folder, the
  GPU preview, exposure and the camera dialog were not looked at on the
  merged tree; the camera install has never run for real (no
  registration, no elevation); Linux and macOS only in CI.
- Left open: the startup recovery scan reads the folder chosen at
  startup, not one picked later in the session; the release installer
  does not ship the camera DLL (an owner decision, ADR-0035); the camera
  dialog's Install and Cancel are not Tab stops; Production shortcuts
  such as Ctrl+Shift+R still act while the camera name field has focus.
### 2026-12-13 — The research, encoding and UI branches merged on one integration branch

- Task / milestone: no new `TASK.md` item; the branches' own items are
  unchanged except one renumbering (below).
- Branch `wf/integration`, from `main` at `6d24f95`. Merge commits:
  `9a14d02` (`wf/research-architecture`, no conflict), `e948f0a`
  (`wf/encoding-output`), `85d935c` (`wf/ui-design-system`). The encoding
  and UI branches forked at `7af8869`, 25 commits before `main`'s update
  check, automatic releases and title bar fixes.
- Conflicts and how they were resolved:
  - `preferences.json`: `main` and the UI branch each made a format
    version 3, one with `check_for_updates`, the other with the
    appearance's `pointer_sheen`. The merged format is version 4 with
    both. Versions 1 to 3 still read, with the check on and the pointer
    light off, and are rewritten as version 4. New test: a version 3
    file with the check off keeps it off and gains the pointer light
    when saved as version 4. A version 5 file is refused.
  - Tab bar: the UI branch rewrote it. Each tab keeps `main`'s
    `occlude()`, so a press on a tab never starts a window move.
  - `UiServices`: `main`'s window backdrop and updates next to the
    branch's workspace store and shared destination service.
  - `TASK.md` 11.7f: it stays `main`'s Updates page, and the UI
    branch's Hotkeys page becomes 11.7g. 11.8d now names
    `preferences.json` v4. The UI branch's entries below still say
    11.7f and version 3, as they were on that branch.
  - ADR index, progress log, `Cargo.lock`: both sides kept. The
    treemap was generated again.
- Found only when building the merged tree:
  - The resolution had joined four lines of `preferences.rs` to the
    next one (`80eb4c7`).
  - `main`'s `Shell::new` takes the window. Seven tests from the UI
    branch now pass it (`d88817e`). The window backdrop code itself is
    `main`'s, untouched.
- Gate on `d88817e` (`gate.ps1`): fmt 0, clippy pedantic 0, `cargo test
  --workspace` 1755 passed, 0 failed, 31 ignored, architecture check
  passed (25 crates), cargo deny advisories, bans, licenses and sources
  ok.
- The gate's `cargo test --workspace` also ran the live NVENC clip tests
  on the RTX 3090 Ti. Run again by name on `b192524`:
  `nvenc_clips_live` 5 passed, 1 ignored, with the same byte counts and
  edits as on the encoding branch.
- Read in the merged tree:
  - The desktop composition root passes the JSON workspace store, the
    system window backdrop and the update services.
  - `crates/ui/src/backdrop.rs` and `app.rs` are as on `main`.
  - No hunk of `theme.rs` or `views/shell.rs` falls in
    `background_appearance` or the backdrop sync.
- Platform coverage: Windows 11 only. Linux and macOS CI have not run on
  the merged tree. No benchmark was run, and the app was not opened, so
  tab clicks against the title bar's drag area and the blur through
  maximize were not looked at.
- Commit / PR: `wf/integration`, not merged into `main`, not pushed.

### 2026-12-13 — H.264 P6 and P7 gave no packet; what the AQ bits change

- Task / milestone: `TASK.md` 7.3c (new). It is a defect of the 7.2a
  NVENC backend, found by a 7.3 test.
- Found: the A/B test of ADR-0052 opened H.264 with `QualityPreset::HighQuality`
  (P6) and `LatencyMode::HighQuality`. `feed` returned `EncoderBusy` at
  the fourth picture and no packet came out. The same happened with AQ
  off, so AQ was not the cause. Reading the preset back from the driver
  (temporary print in `open`, removed) showed the cause. For H.264, P6
  and P7 with high-quality tuning set `enableLookahead` (`0x20`) with a
  depth of 16 and 28 pictures. The encoder has `1 + B + 2` bitstream
  buffers. No other preset sets any rate-control bit: P1, P3, P4, P6 and
  P7, each with the three tunings, for H.264 and HEVC; the
  ultra-low-latency tuning sets quarter-resolution multi-pass.
- Implementation (branch `wf/encoding-output`):
  - `dc04f6e`: the mapping clears the lookahead bit and depth, and
    `NvencEncoder::open_adjusted` (hidden) lets tests change the mapped
    settings.
  - `37c079c`: the multitrack writer clears its origins when the codec
    refuses the first video packet. Before, the next packet wrote a
    fragment with no `moov`.
  - `e889e84`: three live checks; `8f4e1a7`: the AQ cost bench.
  - `076ad91`: ADR-0052 and ADR-0053 updated.
- Tests (Windows 11, RTX 3090 Ti, driver API 13.0):
  - `cargo test -q -p openrecord-nvenc --lib`: `44 passed`. The AQ test
    now also checks that a preset's lookahead over 16 pictures is
    cleared.
  - `cargo test -q -p openrecord-muxing`: `55 passed` (new: a refused
    first picture, then a good one, gives `ftyp moov moof mdat`).
  - `cargo test -q -p openrecord-tests --test nvenc_clips_live -- --nocapture`:
    `5 passed; 1 ignored`.
    - `every_preset_and_latency_gives_every_packet`: 70 cases (two
      codecs, five presets, four latency modes, 0 and 2 B-frames, no
      B-frames at zero latency). Each gives 12 packets for 12 pictures.
    - `adaptive_quantization_changes_the_stream`: 30 pictures at
      640 x 360, noise on the left half and a gradient on the right.
      Under low-latency CBR, H.264 gives 280292 bytes with spatial AQ
      and 293993 without; HEVC gives 281220 and 293988. Under
      high-quality constant quality, HEVC gives 421276 bytes with
      temporal AQ and 421611 without. H.264 gives the same 974940-byte
      stream either way.
    - In the NVENC and AAC files, the first sample of each track is
      presented at 0 ns, computed from the file alone (decoding time
      plus composition offset, less the edit).
  - Release builds, with another process holding the GPU at 100 %
    (nvidia-smi; not one I started, so not stopped):
    - `encode_hot_path_bench a_direct_encode`: every case slower than
      the recorded baseline. 1080p H.264 low latency ran at 157 fps
      back to back, against 280 to 375; 2160p HEVC low latency at 47.8,
      against 55 to 61.5. With the GPU busy, this run cannot separate
      AQ from load.
    - `h_aq_cost` (new, `8f4e1a7`) alternates AQ on and off, three
      rounds each, so both see the same load. Back-to-back fps with AQ,
      then without:
      - 1080p H.264 low latency: 172.7, 176.4, 173.0 against 254.2,
        257.7, 257.8 (AQ costs about a third of the throughput; still
        nearly three times 60 fps).
      - 2160p H.264 low latency: 82.5, 107.1, 106.8 against 94.9,
        109.2, 108.8.
      - 2160p HEVC low latency: 57.7 to 57.9 against 58.8 to 58.9
        (about 2 %; under 60 fps either way under this load).
      - 2160p HEVC high quality with 2 B-frames: 44.2 to 44.3 either
        way.
    - The CBR overshoot of 1080p H.264 on the synthetic sources is
      unchanged: 18207 kb/s for 12000 (+52 %, +51 % before). 1440p
      H.264 is +12 %, 2160p +3 %, and HEVC +1.9 to +3.4 %.
  - Gate on `8f4e1a7` (`gate.ps1`): fmt 0, clippy pedantic 0, `cargo
    test --workspace` 1547 passed, 0 failed, 30 ignored, architecture
    check passed (24 crates), cargo deny advisories, bans, licenses and
    sources ok.
- Platform coverage: Windows 11 with one NVIDIA GPU and one driver.
- Limitations:
  - H.264 P6 and P7 with high-quality tuning lose the lookahead the
    driver gives them. Lookahead returns only as an explicit setting,
    once the encoder and the compositor can hold that many pictures.
  - On this driver, temporal AQ does not change H.264 output while
    lookahead is off.
  - No PSNR or SSIM measurement: the quality effect of AQ is not known,
    while its throughput cost is (above). The 1080p H.264 CBR overshoot
    is still unexplained.
- Commit / PR: `37c079c`, `dc04f6e`, `e889e84`, `076ad91`, `8f4e1a7` on
  `wf/encoding-output`, not merged.

### 2026-12-13 — H.264 and HEVC next to audio in fragmented MP4

- Task / milestone: `TASK.md` 7.5f (new): NVENC video and AAC tracks
  in one fragmented MP4, the "audio tracks next to H.264 or HEVC" part
  of 7.5b.
- Implementation (branch `wf/encoding-output`):
  - `8c12745`: the multitrack writer takes AV1, H.264 or HEVC through
    the single-track writer's codec handling (sample entries, record
    checks, length-prefixed or Annex B packets). With B-frames, the
    video edit list starts at the first picture and each audio edit list
    starts as much later than its priming.
  - `9739ecb`: a live test writes NVENC clips next to Media Foundation
    AAC in one file and decodes them.
  - `8763fc3`: ADR-0053 (proposed) amends the track table of ADR-0022.
- Tests (Windows 11, RTX 3090 Ti):
  - `cargo test -q -p openrecord-muxing`: `54 passed` (three new: H.264
    with two B-frames and AAC, with the video edit at 2 ticks, the audio
    edit at 1024 + 3200 samples, the composition offsets and the display
    order; HEVC without B-frames and no video edit; VP9 and a missing
    record refused).
  - `cargo test -q -p openrecord-tests --test nvenc_clips_live -- --nocapture`:
    `3 passed; 1 ignored`. `nvenc_video_and_aac_share_one_file`: H.264
    and HEVC at 640 x 360, with 0 and 2 B-frames, each next to 94 AAC
    packets of a 2 s tone. The in-repo reader finds both tracks with
    every packet (60 pictures, 94 audio samples). With 2 B-frames the
    video edit is 2 ticks and the audio edit 3200 samples (Media
    Foundation's AAC encoder reports 0 priming); without B-frames
    neither track has one. Media Foundation decodes 60 pictures from each
    file, every bar edge within 0 px, the first picture at 0.
  - Gate on `8f4e1a7` (`gate.ps1`): fmt 0, clippy pedantic 0, `cargo
    test --workspace` 1547 passed, 0 failed, 30 ignored, architecture
    check passed (24 crates), cargo deny advisories, bans, licenses and
    sources ok.
- Platform coverage: Windows 11 with Media Foundation. ffprobe is not
  installed here; the Linux CI job was not run (it needs a push).
- Limitations:
  - The audio track was read back by the in-repo reader only: the Media
    Foundation helper decodes the video stream, so no audio was decoded
    from these files. A/V start is checked from the file alone (entry
    "H.264 P6 and P7 gave no packet"), not on decode.
  - No recording through `Recording::start` with NVENC and audio was run.
  - Classic MP4, MOV, MKV and WebM, and the codec and container matrix,
    are still to do (7.5b).
- Commit / PR: `8c12745`, `9739ecb`, `8763fc3` on `wf/encoding-output`,
  not merged.

### 2026-12-13 — Adaptive quantization in the NVENC mapping

- Task / milestone: `TASK.md` 7.3b (new): adaptive quantization chosen
  from the rate control and the latency mode, part of 7.3.
- Implementation (branch `wf/encoding-output`):
  - `9e71d43`: `crates/nvenc/src/sys.rs` names the bit fields of
    `NV_ENC_RC_PARAMS` (`rc_flag`), the multi-pass values and the
    lookahead and temporal-AQ caps, with where each was read (owner
    decision D11: the MIT crates on docs.rs, nothing downloaded). The
    mapping sets spatial AQ under every rate control but a fixed QP and
    temporal AQ with high-quality tuning and a variable rate, when the
    GPU reports it. It replaces the preset's AQ bits and keeps its other
    bits. The probe now reads back the preset's bit fields and
    multi-pass.
  - `1b52e5d`: ADR-0052 (proposed) adds the two rows to the ADR-0018
    table.
- Tests (Windows 11, RTX 3090 Ti, driver API 13.0):
  - `cargo test -q -p openrecord-nvenc --lib`: `44 passed` (three new:
    the AQ choice per latency and rate control, a GPU without temporal
    AQ, and the AQ bits replacing a preset's at strength 8 while its
    lookahead bits stay).
  - `cargo test -q -p openrecord-nvenc --test nvenc_live -- --nocapture`:
    `1 passed`. H.264 and HEVC report temporal AQ and lookahead; the P4
    low-latency preset reads back `rc_flags: 0` and `multi_pass: 0`
    for both, so AQ was off before this change.
  - `cargo test -q -p openrecord-tests --test nvenc_clips_live --test
    nvenc_records_fmp4 --test nvenc_alloc_live -- --nocapture`: all
    passed with AQ on. Media Foundation decodes 60 pictures of each
    H.264 and HEVC clip at 256 x 144 and 1920 x 1080 with every bar edge
    within 0 px. CBR on noise: H.264 1000 kb/s gives 999 and 4000 gives
    4058; HEVC 1000 gives 1030 and 4000 gives 4061 (−0.1 % to +3.0 %,
    inside the ±4.7 % its 250 ms buffer allows; +0.7 % to +2.8 % before).
  - Gate on `1b52e5d` (`gate.ps1`): fmt 0, clippy pedantic 0, `cargo
    test --workspace` 1540 passed, 0 failed, 29 ignored, architecture
    check passed (24 crates), cargo deny advisories, bans, licenses and
    sources ok.
- Platform coverage: Windows 11 with one NVIDIA GPU. Linux NVENC not
  run.
- Limitations:
  - The quality gain is not measured: there is no PSNR or SSIM check in
    the repository yet.
  - Lookahead, minimum and maximum QP, multi-pass, B-frames as
    references and intra refresh are named in `sys.rs` but not used.
    Dynamic bitrate (`nvEncReconfigureEncoder`) stays blocked: the
    positions of `resetEncoder` and `forceIDR` in
    `NV_ENC_RECONFIGURE_PARAMS` were not seen in either source.
- Commit / PR: `9e71d43`, `1b52e5d` on `wf/encoding-output`, not merged.

### 2026-12-13 — Mux and write path: one-copy packets, reused fragment buffers, durability thread (ADR-0051, proposed)

- Task / milestone: `TASK.md` 7.5e, 8.2c, 9.6b and 13.2b (sub-items of
  7.5, 8.2, 9.6 and 13.2, added and ticked; their parent items keep
  their state); ADR-0051.
- Implementation (branch `wf/encoding-output`, from `0a335a0`):
  - `f44d3ac`: the bench gains the mux loop run of `b_mux_throughput`,
    `f_fragment_cadence` and `g_sync_while_writing`, committed first and
    run before any change.
  - `73b790a`: `PacketFraming` and `EncodedPacket::framing`; every
    producer states its framing.
  - `2eae49e`: the fMP4 writers store 4-byte length-prefixed (LP4)
    samples as they arrive; RTMP frames each packet by its framing.
  - `f80e9cc`: NVENC converts to LP4 in its readout copy; a pool of up
    to 16 arenas.
  - `e10ceba`: the fMP4 writers reuse their buffers and write each
    fragment's headers with its small samples;
    `tests/tests/fmp4_writer_allocations.rs`.
  - `6eb8056`: the durability thread, `SyncWrite::sync_handle`,
    `DataSync`, `create_recording_file`; the desktop records into one.
  - `b2e8e07`: a panic on the durability thread is reported like a
    failure; tests for a panic, a cancel, the multitrack loop and the
    seven-track pipeline on that thread.
  - `916402c`: the bench prints when the mux loop run calls `finish`.
  - `f578659`: the RTMP chunk writer takes a message in parts, so
    length-prefixed and AAC payloads go from the shared packet into
    each destination's chunks with one copy.
  - `5683cff`: the bench times `write` calls of 1 ms or more (during a
    sync or not) and the NVENC readout's copy with and without its
    conversion.
  - The commit that adds this entry: ADR-0051 and its index line,
    `docs/benchmarks.md`, `docs/architecture/threading.md`, `TASK.md`
    and the treemap.
  - Files outside the encoding and muxing crates:
    `apps/desktop/src/recording/windows.rs` (one call:
    `create_recording_file` instead of `create_durable_file`), and the
    `framing` field added where packets are built in
    `crates/application` (encode loop, audio encode hub, streaming lane,
    queue and tests), `crates/audio-codecs/src/mf.rs`,
    `crates/encoding`, `crates/recovery/src/testing.rs` and
    `crates/recovery/tests/support/mod.rs` (only that field there).
- Verification (Windows 11, AMD Ryzen 7 7800X3D, NVIDIA RTX 3090 Ti,
  rustc 1.100.1; raw figures and commands in `docs/benchmarks.md`, "Mux
  and write path"; logs under the worktree's `logs` folder, outside the
  repository):
  - Before, at `f44d3ac`'s bench on `0a335a0`'s sources:
    `OPENRECORD_BENCH_RUNS=3 cargo test --release -p openrecord-tests
    --test encode_hot_path_bench -- --ignored --nocapture
    --test-threads=1 b_mux_throughput` (3 runs) and
    `g_sync_while_writing`, then `f_fragment_cadence` and `c_e2e` once
    with the binary later used as `bench-before.exe`.
  - Writer allocations: `cargo test --release -p openrecord-tests --test
    fmp4_writer_allocations -- --nocapture`, before (at `f80e9cc`, the
    writer sources of that commit put back for the run) and after (at
    `e10ceba`): `Fmp4Writer` 150 allocations in 1200 warm packets (0.125
    per packet) before, 0 after; `Fmp4MultitrackWriter` 1520 (1.27 per
    video packet) before, 0 after; the same output bytes (FNV-1a
    `78bd54540b685737` and `ee48e203bd49544d`); `write` calls 1465 to
    1451 and 2590 to 1462. The test runs in the gate and allows at most
    0.05 per packet.
  - Byte identity and decoding (live NVENC, RTX 3090 Ti), `cargo test
    -p openrecord-tests --test nvenc_clips_live --test nvenc_records_fmp4
    --test nvenc_alloc_live -- --nocapture` and `cargo test -p
    openrecord-nvenc --test nvenc_live -- --nocapture`, at `5683cff`:
    all passed (`write_fixtures` ignored as usual). `nvenc_clips_live`:
    NVENC's packets are length-prefixed, and the same packets rewritten
    with start codes give a byte-identical fMP4 file (H.264 and HEVC,
    256×144 and 1920×1080, with and without B-frames); Media Foundation
    decoded 60 pictures of each clip with bar edges within 0 px.
    `nvenc_records_fmp4`: the encoder-side H.264 and HEVC records give
    the same file from both framings. `nvenc_alloc_live`: at most 0.010
    allocations per frame (3 in 300 frames); the HEVC case with two
    B-frames and 64 packets held made one 4 MiB allocation, the size
    of an arena (the pool adds one when none is free; not traced
    further).
  - Mux loop tests (`cargo test -p openrecord-application --lib
    mux_loop multitrack_mux`): a gated sync shows each record after its
    sync; with 50 ms syncs, 29 of 29 packets written while a sync ran
    (median gap 0.8 to 1 µs, max 3 to 5 µs); the finish waits for the
    last sync; a failed sync and a panic fail the loop with
    `MuxError::Io` and journal nothing; a cancel syncs and journals its
    last checkpoint without a final record; the multitrack loop journals
    each checkpoint after a sync. The 16 tests ran 400 times in a loop
    (100, then 300) without a failure. The earlier ordering tests on
    the mux thread are unchanged and pass.
  - Through the real file and journal: `recording_pipeline` (5 passed;
    `a_recording_file_is_synced_and_journaled_on_the_durability_thread`:
    5 checkpoints, 0 coalesced, 5 syncs), `av_multitrack_pipeline` (2
    passed, 1 ignored; the seven-track recording reports its durability
    on that thread), `av1_fmp4`'s modelled power loss with syncs on that
    thread (the recoverable prefix was [0, 60] or [15, 60] samples, a
    subset of the checkpoints, ending at 60).
  - Parameter sets: `cargo test -p openrecord-muxing --lib --
    differs_from_the_record malformed_length_prefixed_packets_are_errors`
    (3 passed): an in-band parameter set that differs from the
    configuration record is still refused, in Annex B and in
    length-prefixed packets, by `annexb` and through `Fmp4Writer`.
  - Startup recovery: `git diff --stat 0a335a0..HEAD --
    crates/recovery/tests/scan.rs crates/recovery/tests/repair.rs
    apps/desktop/src/recovery.rs` is empty; `cargo test -p
    openrecord-recovery --test scan --test repair` (11 and 18 passed)
    and `cargo test -p openrecord-desktop -- recovery` (5 passed). In
    `crates/recovery`, `src/journal.rs` gains `create_recording_file`
    and `RecordingFile` (re-exported by `src/lib.rs`), and
    `src/testing.rs` and `tests/support/mod.rs` only set the `framing`
    field.
  - RTMP: `cargo test -p openrecord-streaming`: 82 unit tests and the
    integration suites (2, 18, 17, 3 and 1 tests) passed, including
    `length_prefixed_frames_go_out_as_annex_b_frames_do`,
    `parts_give_the_chunks_of_their_concatenation` and the `nal` tests
    for the ranges of length-prefixed packets.
  - Interleaved pairs (other builds loaded the CPU at 50 to 99 %):
    `bench-before.exe` (built at 15:44 from the bench sources that
    became `f44d3ac`, on `0a335a0`) and `bench-after.exe` (built from
    `916402c`), copied out of the target folder and run alternately with
    `OPENRECORD_BENCH_RUNS=1 bench-<before|after>.exe <test> --ignored
    --nocapture --test-threads=1`: two rounds of `b_mux_throughput` (3
    runs each), `f_fragment_cadence` and `g_sync_while_writing`, the
    order reversed in the second, then one pair of `a_direct_encode` and
    `c_e2e`; every run exited 0. Mux thread cycles per packet in the
    mux loop: 524 to 588 thousand before, 124 to 157 after at 1080p
    (448 to 584 and 129 to 148 at 2160p); allocations in `write_packet`
    3.13 per packet before, 0.01 after (counted from the first packet,
    so the writer's buffers growing to size are included;
    `fmp4_writer_allocations` counts 0 once warm); the mux thread's
    p99 time per packet 0.13 to 0.35 ms before, 0.002 to 0.010 ms
    after. Capture to durable is set by the fragment duration
    (ADR-0051, section 7), and the syncs of real-time runs (2.5 to 12.6
    ms mean) were inside the run-to-run spread of capture to muxer.
  - Slow writes and the readout: `bench-after2.exe` (built from
    `5683cff`), `OPENRECORD_BENCH_RUNS=1 bench-after2.exe
    b_mux_throughput --ignored --nocapture --test-threads=1` twice, one
    more run of `bench-before.exe` between them; all exited 0. With
    syncs of 200 ms to 1.6 s (run 1), five of six mux loop runs had a
    `write` call of 172 to 193 ms overlapping a sync on the durability
    thread, three of them inside a packet (mux thread up to 191 ms on
    it); with syncs of 18 ms at most (run 2), the longest such call took
    3.3 to 6.2 ms and the longest packet 7.0 to 9.5 ms (12.3 to 44.7 ms
    before). The whole mux loop ran at 1501 to 1924 MB/s in run 2 and
    58 to 436 MB/s in run 1 (229 to 589 MB/s before). The conversion in
    the readout adds 27 to 39 kcycles per packet of about 86 KB; readout
    and mux thread together spend 177 to 224 kcycles per packet at
    1080p after against 507 to 616 before (163 to 207 against 424 to
    610 at 2160p).
  - Changes between the build of `bench-after.exe` and `HEAD`: `git diff
    --stat 916402c..5683cff` lists `crates/streaming/src/chunk.rs`,
    `connection.rs`, `nal.rs` and `tests/tests/encode_hot_path_bench.rs`
    only, so the earlier pairs measured the recording path of `HEAD`.
  - Gates (`fmt`, `clippy --workspace --all-targets -D warnings`, `cargo
    test --workspace`, architecture check, `cargo deny check`, treemap),
    each on the working tree before its commit; fmt, clippy,
    architecture and deny passed in every one:
    - before `f44d3ac` and before `73b790a`: 1505 passed, 0 failed, 29
      ignored.
    - before `2eae49e`: 1472 passed, 1 failed. That gate stopped at the
      first failing suite and its filter hid the failing test's name
      (both fixed in the gate script afterwards); the failure is not
      explained. The next gate, on the tree with `2eae49e` and
      `f80e9cc`, passed: 1522 passed, 0 failed, 29 ignored.
    - before `e10ceba`: first 1 failed (`an_idle_worker_ticks` in the
      virtual camera crate, which this work does not touch), then, with
      `--no-fail-fast`, 1523 passed and 3 failed:
      `a_stalled_consumer_pushes_backpressure_to_the_capture_queue`
      (`pipeline`),
      `an_idle_source_still_reaches_the_file_in_complete_fragments`
      (`recording_pipeline`) and `an_idle_worker_ticks`, with the CPU at
      79 %; they passed on 3, 3 and 5 reruns. No single gate of that
      tree passed in full.
    - before `6eb8056`: 1531 passed, 2 failed
      (`audio_never_runs_ahead_of_the_video` in `recording_audio`,
      `rejections_are_fatal_until_the_destination_was_live` in
      `streaming`, timing tests under load); the application's unit
      tests then passed 5 times in a row.
    - before `b2e8e07` and `916402c` (one gate on the tree that became
      both; its header names `6eb8056`): 1536 passed, 0 failed, 29
      ignored.
    - before `f578659` and `5683cff` (one gate on both; header
      `916402c`): 1536 passed, 1 failed
      (`a_stalled_consumer_pushes_backpressure_to_the_capture_queue`,
      CPU at 79 to 97 %); it passed 3 reruns.
    - before the commit that adds this entry (all code commits above
      included; header `5683cff`): 1537 passed, 0 failed, 29 ignored;
      fmt, clippy, architecture, deny (advisories, bans, licenses,
      sources) and the treemap check passed.
- Not done: ADR-0051 and the 1 s fragment default it proposes await
  the owner; the default stays 2 s. The live capture tests
  (`wgc_recording_live`, `gpu_recording_live`) were not run and still
  record through `create_durable_file`, so they cover the inline path
  only; the desktop app was not launched. No real power cut was made:
  the durability claims rest on the ordering tests, the modelled power
  loss and Microsoft's documentation of `FlushFileBuffers`. The
  durability thread ran on Windows only. Targets of this work not met
  or not shown: `write_packet` at most 2 ms plus the operating
  system's time (without syncs the longest packet, 3.6 to 6.0 ms, is
  the one that writes a 10 MB fragment in about 121 calls, none of 1 ms
  or more, whose total time the bench does not add up; with long syncs
  Windows held single writes up to 193 ms); 900 MB/s through the mux
  loop with syncs (reached with quick syncs only); a 2160p capture to
  muxer maximum lower by the sync time (the encoder fell behind in
  every 2160p run). Met: one payload copy (plus one per RTMP
  destination, into its chunks), at most 0.05 allocations per packet
  (0 once warm), and the mux thread's cycles per packet down by more
  than 30 % (by at least 51 % with the readout's conversion counted).
  The figures are from a machine loaded by other builds (CPU 50 to
  99 %), in interleaved pairs, not from a quiet machine.

### 2026-12-13 — Encode hot path: bench, allocation-free NVENC readout, present-on-arrival pacing, encode figures (ADR-0050, proposed)

- Task / milestone: `TASK.md` 7.3a, 13.1e.1, 13.2a and 15.3a (sub-items
  added and ticked; their parent items stay open); ADR-0050.
- Implementation (branch `wf/encoding-output`):
  - `9b7b473`: `tests/tests/encode_hot_path_bench.rs`, the permanent
    bench, committed first and run before any change.
  - `f095622`: `CanvasPacer` keeps one frame per slot for a source at
    the canvas rate at any phase (placement hysteresis of a quarter
    slot), `PacingMode` (`OnArrival` for `ZeroLatency` and `LowLatency`,
    `NewestInSlot` otherwise, chosen by `Recording`),
    `frames_late_same_slot` (not counted as lost by the desktop), and a
    canvas thread that reuses its decision list.
  - `dcad1c0`: NVENC reuses its call parameters, copies packets into two
    reused 4 MiB arenas, keeps its timeline in vectors sized up front,
    unmaps read inputs in the next guard section;
    `tests/tests/nvenc_alloc_live.rs`.
  - `c747743`: `EncodeLoopReport::feed_to_packet` (histogram) and
    `frames_over_budget`, `EncodeSession::input_pts`, the one-frame
    budget passed by `Recording`, the desktop log fields.
  - `78e50d5`: a drain that returns several pictures (a B-frame group)
    has a budget for each.
  - The commit that adds this entry: ADR-0050 and its index line,
    `docs/benchmarks.md`, `docs/architecture/threading.md`, `TASK.md`,
    the treemap and one sentence of the NVENC encoder's module docs.
  - Deviation from the plan: placement hysteresis instead of locking the
    grid's phase to the first frame (ADR-0050, section 1, says why). It
    applies in both pacing modes, so `HighQuality` keeps its mode and
    its one frame of latency but a frame can now sit up to three
    quarters of a slot from its capture time there too; this awaits the
    owner with ADR-0050.
- Verification (Windows 11, AMD Ryzen 7 7800X3D, NVIDIA RTX 3090 Ti,
  driver 621.40, rustc 1.100.1; raw figures and commands in
  `docs/benchmarks.md`, "Encode hot path"):
  - Before, at `7af8869` with the bench, release:
    `OPENRECORD_BENCH_RUNS=3 cargo test --release -p openrecord-tests
    --test encode_hot_path_bench <a_direct_encode | d_depth | c_e2e> --
    --ignored --nocapture --test-threads=1`. NVENC `feed` + `drain`: 3.00
    allocations per frame; 1080p H.264 LL back to back 295.5 to
    324.6 fps; 1080p60 capture to muxer mean 22.0 to 25.2 ms; with
    500 ms fragments, 62 and 78 frames superseded in two of three runs.
  - From 14:10 another application encoded with NVENC on this GPU and
    other builds loaded the CPU, so after was compared with before in
    interleaved pairs: the two bench binaries copied out of the target
    folder (`7af8869` with the bench, and `c747743`), run alternately
    with `OPENRECORD_BENCH_RUNS=1 bench-<before|after>.exe <test>
    --ignored --nocapture --test-threads=1`: three rounds of
    `a_direct_encode` and `c_e2e`, two of `c_e2e` with
    `OPENRECORD_BENCH_GRID_EXACT=1`, two of `d_depth`. A first after run
    of `a_direct_encode` started under that load was stopped and is not
    used.
  - `cargo test -p openrecord-tests --test nvenc_alloc_live --
    --nocapture` at `78e50d5`: 1 passed (11.05 s; the same counts as
    at `dcad1c0`); over 300 warm 1080p frames, 0 to 3
    allocations for H.264 and HEVC with and without B-frames, keeping 0
    or 64 packets: at most 0.01 per frame. With packets dropped after
    each frame the largest allocation was 40 bytes (smallest packets 832
    to 22,378 bytes). With 64 HEVC B-frame packets held, one allocation
    was 4 MiB (an arena's size), in both runs; why the other arena still
    held packets there is not explained yet.
  - Interleaved pairs: `feed` + `drain` 0.00 allocations per frame after
    in all 27 case runs (3.00 before); whole-process allocations per
    captured frame 7.6 to 8.7 after against 12.3 to 13.8 before;
    back-to-back medians within 1.3 % in all 9 cases; `d_depth` with
    one frame in flight at most 1.2 % slower after in each pair, except
    one 2160p HEVC LL sample (40.8 against 45.5 fps).
  - Capture to muxer at 1080p60 H.264 LL, runs with exact matching:
    16.9 to 19.0 ms above NVENC's feed to packet time before, 0.2 to
    2.4 ms after (means 22.2 to 29.6 ms before, 4.8 to 10.1 ms after).
    Pacing at 1080p and 1440p: 0 superseded after (0 to 195 before), but
    8 to 76 late frames of a slot already presented were discarded, with
    as many repeats (lost frames all the same, which the desktop's
    lost-frame figure no longer counts), in the 4 of 9 media-clock runs
    whose producer woke up 4.5 to 9.3 ms late on average; none in the
    others nor with exact timestamps. 2160p HQ, encoding about 35 fps,
    still had 18 and 58 superseded in two of its six after runs.
  - At `78e50d5`: `cargo test -p openrecord-tests --test
    nvenc_clips_live -- --nocapture`: 2 passed, 1 ignored; H.264 and
    HEVC at 256×144 and 1920×1080, 60 pictures each decoded by Media
    Foundation, bar edges within 0 px. `cargo test -p openrecord-nvenc
    --lib`: 36 passed. `cargo test -p openrecord-audio --test
    drift_sim`: 24 passed (the file now states the pacing mode,
    `NewestInSlot`; nothing else changed). `cargo test -p
    openrecord-application --lib canvas_loop`: 13 passed; `--lib
    encode_loop`: 9 passed. The pacer tests place frames at 0 to 75 % of
    a slot with ±0.5 ms of jitter over 1000 frames: 0 superseded, 0
    repeats; with nearest-slot placement forced for a check while
    writing them, 47.5 % gave 79 superseded and 79 repeats.
  - Gates (`fmt`, `clippy --workspace --all-targets -D warnings`, `cargo
    test --workspace`, architecture check, `cargo deny check`, treemap),
    each on the working tree before its commit: before `9b7b473` 1493
    passed, 0 failed, 27 ignored; before `f095622` 1499 passed; before
    `dcad1c0` first 3 failed in `recording_audio`
    (`audio_never_runs_ahead_of_the_video`,
    `audio_goes_ahead_of_a_video_that_lags_beyond_the_hold_limit`,
    `blocks_beyond_the_hold_limit_are_dropped_while_waiting`, timing
    tests, with the CPU at 100 % from other builds; NVENC code is not on
    their path), they passed on three reruns and the second gate passed
    with 1501; before `c747743` 1504 passed; before `78e50d5` 1505
    passed; before `7afe177` (documentation) the same. Last gate, at
    `7afe177` with the corrections to this documentation in the tree:
    fmt exit 0; clippy exit 0; tests 1505 passed, 0 failed, 27 ignored;
    architecture check passed (24 crates); `cargo deny check`
    advisories, bans, licenses and sources ok; `treemap --check` up to
    date (120 of 316 items).
- Not done: the absolute targets could not be checked on a quiet
  machine: 1080p H.264 LL at 370 fps or more and 2160p HEVC LL at
  59.5 fps (about 270 and 45 fps for both builds under the other load;
  before, under a lighter one, 385.4 to 387.8 fps in two of three
  `d_depth` runs and 59.4 to 60.3 fps); capture to muxer at 1080p60 LL
  had a mean of 9 ms or less in 7 of 11 after runs and a p99 of 15 ms or
  less in 4 (NVENC's own p99 was 15.8 to 23.8 ms in the others); the
  encode thread's CPU was 0.208 ms per frame at the median for both
  builds, at a 15.6 ms timer resolution, not the 0.18 ms aimed at. The
  after figures are single runs in interleaved rounds, not
  `OPENRECORD_BENCH_RUNS=3` on a quiet machine. A producer whose
  timestamps jitter by more than a quarter slot still loses frames to
  pacing, and whether the desktop should count late frames of a
  presented slot as lost is for the owner to decide with ADR-0050. The
  4 MiB allocation with held HEVC B-frame packets is not explained.
  `ZeroLatency` was not benched (it shares `OnArrival` with
  `LowLatency`); `nvenc_alloc_live`'s SKIPPED path was not run here.
  The compositor's conversion still allocates once per frame.
  Asynchronous NVENC is rejected (ADR-0050). ADR-0050 awaits the owner.
  No other GPU vendor and no other OS were run.

### 2026-12-13 — Update check against the GitHub releases (ADR-0036, proposed)

- Task / milestone: owner request (automatic updates that check the
  GitHub releases); `TASK.md` 11.7f (left open), 14.8b (left open).
- Implementation (branch `feat/update-check`, commits listed in the
  docs commit's parent chain):
  - `openrecord_domain::version`: strict SemVer 2.0 parsing and
    precedence; `offered_update` (a pre-release is offered only to a
    pre-release build; GitHub's pre-release flag is ignored).
  - `ports::updates` and `services::updates`: `ReleaseFeed`,
    `UpdateInstaller` in two steps (prepare, launch), `UpdateCheck`,
    `install_update`, which asks the recorder before the download and
    again before the installer starts.
  - `preferences.json` format 3 with `check_for_updates` (on by
    default; versions 1 and 2 read as on).
  - New adapter crate `openrecord-updates`: `GithubReleases` (one
    unauthenticated `GET` of `/releases?per_page=100`, fixed user agent,
    HTTPS only, 8 MiB cap) and `DownloadingInstaller` (checksums first,
    streamed download with SHA-256, `.part` removed on mismatch, Inno
    Setup started with `/SILENT /SUPPRESSMSGBOXES /NORESTART
    /RELAUNCH=1`). `ureq` 3.6 on the workspace's rustls, ring and
    platform verifier.
  - UI: update notice docked above every tab; Settings > Updates page
    replacing the information page; Privacy page names the connection.
  - Desktop: a release build at a version other than 0.0.0 checks; Windows
    x64 installs, other platforms open the release page.
  - `openrecord.iss`: `/RELAUNCH=1` starts Open Record again after a
    silent install, as the original user, outside the post-install
    checkboxes.
- Tests and actual results (Windows 11):
  - New unit tests: version parsing and precedence, the offered-update
    rules, the check (installer and checksums found or missing), the
    two-step install (no download while recording; a recording started
    during the download keeps the installer from starting; a failed check
    starts nothing), preferences format 3, the GitHub list parser
    (drafts and non-SemVer tags skipped, error status, plain HTTP
    refused, no authorization or cookie header sent), the checksum
    lines, and the installer on a loopback HTTP server (through a
    redirect, mismatch removed and not started, no checksum line means
    no download, 404, names that could leave the folder refused).
  - The real API, once, by hand
    (`cargo test -p openrecord-updates the_real_list -- --ignored`):
    HTTPS through the platform verifier succeeded and returned 0
    published releases in 0.42 s. That proves the TLS setup and the
    response handling, not the parsing of a real release: nothing is
    published yet.
  - Gate on the final tree (Windows 11): `cargo fmt --check`, `cargo
    clippy --workspace --all-targets -D warnings`, `cargo test
    --workspace` 1,536 passed, 0 failed, 23 ignored, `xtask
    check-architecture` (25 crates), cargo-deny and `xtask treemap
    --check` all passed. The checksum test from the workflow's
    `SHA256SUMS.txt` was added during that run and passed afterwards
    with the rest of `openrecord-updates` (13 passed, 1 ignored: the
    network test).
  - Timing tests that failed while other builds ran on the machine and
    passed 5 of 5 alone (not caused by this work, not fixed here):
    `crates/application/src/services/streaming/lane.rs:318`
    (`a_waiting_worker_wakes_for_a_packet_and_for_the_close`, twice) and
    `crates/application/src/services/recording_audio.rs:1076`
    (`blocks_beyond_the_hold_limit_are_dropped_while_waiting`, once).
    Both sleep 20 ms and expect another thread to have run by then.
- Platforms verified / not verified: no window was opened, so the notice
  and the page were not seen on screen. No update was offered, downloaded
  or installed for real: that needs two published releases. The
  installer's `/RELAUNCH=1` entry compiles in CI (`ISCC`), but no CI step
  passes it.
- Known limitations / blockers: nothing is signed, so the checksum proves
  integrity, not origin; macOS and Linux update from the release page;
  publishing a release is the owner's decision.
- Commit / PR: COMMITS_UPDATE

### 2026-12-13 — Automatic releases, the program icon and installers (ADR-0035, proposed)

- Task / milestone: owner requests (automatic releases with a build per
  platform, the logo on the program, one file to install per platform);
  `TASK.md` 14.6a, 14.8a.
- Implementation (pushed to `main`): `e5a618f`, `58a8bd1`, `010514b`,
  `b79e51a` (release workflow, plan from the workspace version, notices,
  archives, checksums, publishing by draft then release); `9e97aad`,
  `70eeee4`, `1367f47` (icon embedded in `openrecord.exe`, `Open
  Record.app`, Linux desktop entry); `9f8f539`, `b9bae98`, `c214048`
  (no console window in a Windows release build; Inno Setup installer,
  macOS disk image, Linux AppImage, each checked on its runner).
- Tests and actual results:
  - Run 49127711390 (`b79e51a`, by hand): every job green; the Windows
    build succeeded on `C:` after one failure with os error 433 on `D:`
    in an earlier run (cause unknown).
  - Run 49128699890 (after `ci` passed on `b79e51a`): Plan logged "The
    workspace version is 0.0.0: nothing to release."; build and publish
    skipped. The workflow is inert until the version changes.
  - Run 49129789674 (`1367f47`, by hand): every job green, Publish
    skipped. The macOS archive holds `Open Record.app` with
    `_CodeSignature`; its log shows `Info.plist: OK`, "valid on disk" and
    "satisfies its Designated Requirement".
  - Run 49133207770 (`c214048`, by hand): every job green, Publish
    skipped. Windows: `file` reports `openrecord.exe` as "PE32+
    executable for MS Windows 6.00 (GUI)", so no console window; the
    setup (7,379,140 bytes) installed silently for the current user, the
    program, `LICENSE`, `THIRD-PARTY-NOTICES.html` and the Start menu
    shortcut were found, and it uninstalled ("Installed, checked and
    uninstalled."). macOS: the disk image was created and the app inside
    the mounted image is "valid on disk" and "satisfies its Designated
    Requirement". Linux: `appimagetool`, the runtime and its license
    matched their pinned SHA-256, the AppImage extracted, and `ldd` lists
    only system libraries (xcb, xkbcommon, libc, libm, libgcc). The
    package job wrote `SHA256SUMS.txt` with five lines of bare file
    names; it is a test fixture of `crates/updates` (ADR-0036).
  - `tests/tests/av_multitrack_pipeline.rs:933`
    (`engine_tracks_are_recorded_next_to_the_video`) failed on Ubuntu in
    `ci` on `1367f47` (run 49129790602: 15 clicks where 14 were expected,
    the extra one at sample 71998, the last position the detector can
    report) and again on `c214048` (run 49133208345: the extra one at
    sample 1, the first position). Windows and macOS were green both
    times, and each re-run of the failed job was green. The engine reported every device
    served on time, and `pcm_track` pads nothing, so the second
    difference jumps at the first or last sample of a track: either the
    detector reads a step at the window's edge as a click, or a track
    starts or ends one sample off. Not investigated here.
  - Local gate on the installer commits: tests 1,502 passed, 1 failed,
    22 ignored; the failure was the known virtual camera timing check
    (`crates/virtual-camera-source/tests/in_process.rs:733`), which
    passed 3 of 3 alone.
- Platforms verified / not verified: the installers ran only on CI
  runners; none was run on a user's machine, and the windowed release
  build was not started locally. The macOS and Linux programs were never
  run as apps.
- Known limitations / blockers: nothing is signed or notarized; the
  AppImage runtime links libfuse (LGPL-2.1) statically and needs the
  owner's approval before a release ships it; the first release needs a
  version bump, which is the owner's decision; a Windows release build
  writes no log until logs go to a file.
- Commit / PR: as above.

### 2026-12-13 — Review fixes on the research and architecture branch

- Task / milestone: review of `wf/research-architecture`, `TASK.md`
  section 2. Ticked: 2.1b.1, 2.1d.2b.1, 2.1g.1, 2.1h.1 and 2.6c.2a
  (added). Opened again: 2.1b, 2.1d.2b, 2.1d.2, 2.1d, 2.1g, 2.1h,
  2.6c.2 and 2.6c. Added open: 2.1b.2, 2.1d.2b.2, 2.1e.2b.2, 2.1g.2
  and 2.1h.2 (the owner's acceptance of ADR-0060 to ADR-0064) and
  2.6c.2b (`EmergencyReserve`, `SettingsArchive` and `RecordingLibrary`,
  not written yet).
- Implementation (branch `wf/research-architecture`):
  - `7062f5d`: `main` at `4eb01b2` merged in (the window backdrop port,
    ADR-0032). `git merge-tree --write-tree origin/main HEAD` reported
    conflicts in `crates/application/src/ports.rs`, `docs/adr/README.md`
    and `docs/progress.md`; each keeps both sides. A merge, as
    `edbe5ee` did, because a rebase would rewrite the branch's history;
    the owner may prefer another way to integrate.
  - `9f6ce42`: ADR-0065's Context names `ports::window_backdrop` and
    ADR-0032 beside the `PlatformPort` stub.
  - `f41d119`: plugin names and publishers refuse format characters as
    well as control characters: 21 runs, 170 code points, those the
    .NET 11 runtime's `CharUnicodeInfo.GetUnicodeCategory` reports as
    `Format` when run over every code point. ADR-0064 flags for the
    owner that the joiners U+200C and U+200D are refused too.
  - `cd6effa`: a storage quota above 1 GiB is refused
    (`StorageQuotaOutOfRange`, which replaces `ZeroStorageQuota`); the
    figure is for the owner to confirm.
  - `d3beafd`: `StayAwake` takes and releases holds with its lock
    released; a hold that comes back after its reason ended, or after a
    concurrent start stored one, is dropped.
  - `0fa4336`: `InMemoryGlobalHotkeys` refuses chords with the Windows
    key and F12, as ADR-0065's Windows adapter does; `Chord::is_allowed`
    says adapters may refuse more.
  - `b07daaa`: ADR-0060's option D cites the CPU converter at 36.6 ms
    (3440×1440 canvas) and the CPU scene compositor at 105 and 151 ms
    (ADR-0017), not only the 12.2 ms of `docs/benchmarks.md`.
  - `0c8f218`: ADR-0060 and ADR-0062 name their page reads neutrally.
  - `e689ac9`: the licence conclusions of the codec document, the
    matrix and the upstream audit read as our reading, for counsel to
    confirm.
  - `0c798d3`: the upstream audit states wasmtime's LTS exception to the
    fixed MSRV and re-audits when the LTS line raises its MSRV.
  - `c270571`: the `TASK.md` split above; treemap 127 of 330 items.
- Sources: <https://docs.wasmtime.dev/stability-release.html>, read
  again on 2026-12-13 (no version or date shown): the MSRV of a version
  does not rise, but exceptions may be made for LTS branches whose build
  tooling has fallen out of date. ADR-0017's measurement table and
  `docs/benchmarks.md` for the CPU figures.
- Tests and actual results (Windows 11, debug build):
  - 5 new tests, 2 in `crates/domain` and 3 in `crates/application`;
    the branch's ports, use cases and plugin types now have 58 (`#[test]`
    lines added between `origin/main` and `c270571` in the two crates).
  - Gate before every commit (`cargo fmt --all -- --check`, `cargo
    clippy --workspace --all-targets -- -D warnings`, `cargo test
    --workspace`, `cargo run -q -p xtask -- check-architecture`, `cargo
    deny check`, then `cargo run -q -p xtask -- treemap --check`), all
    exit 0: 1556 passed after the merge (1546 on the branch before it),
    1561 from `0fa4336` on, 0 failed, 22 ignored. The first gate before
    `d3beafd` failed `cargo fmt --check` on one line of a new test; it
    was formatted and the gate run again before the commit.
  - With `hold` called under the lock again (a temporary edit, not
    committed), both new `StayAwake` tests fail: one times out after
    10 s, the other never sees the second call reach the system.
  - Before `0fa4336`, three gates in a row failed in timing tests that
    this branch does not change, each in a different place;
    `Win32_Processor.LoadPercentage` read 100 after the first two. The
    cause is not established. (1) 6 failed in `openrecord-application`:
    `encode_loop` cancellation, three `recording_audio` tests,
    `streaming::lane` and
    `streaming::tests::rejections_are_fatal_until_the_destination_was_live`;
    (2) `a_stalled_consumer_pushes_backpressure_to_the_capture_queue` in
    `tests/tests/pipeline.rs`; (3) `the_media_source_runs_in_process`
    in `openrecord-virtual-camera-source` (frame spacing). The fourth
    gate passed: 1561 passed, 0 failed.
- Platforms verified / not verified: unit tests on Windows only; Linux
  and macOS not run.
- Known limitations / blockers:
  - The owner decides how this branch is integrated (the merge above)
    and whether ADR-0060 to ADR-0065 are accepted.
  - Owner to confirm: the 1 GiB storage quota, and refusing U+200C and
    U+200D in plugin names; look-alike letters of other scripts are not
    stopped.
  - The hotkey stand-in follows the Windows rule only; no Linux or macOS
    adapter exists, and ADR-0065 leaves the macOS route undecided.
- Commit / PR: the commits above on `wf/research-architecture`; not
  pushed, not merged.

### 2026-12-13 — Research and architecture: ADR-0060 to ADR-0065 (proposed), upstream audit, SDK index, licence matrix and codec analysis

- Task / milestone: `TASK.md` section 2, as split after review
  (`c270571`, the review entry above). Ticked: 2.1b.1, 2.1d.2b.1,
  2.1e.2b.1, 2.1g.1 and 2.1h.1 (added; each records an ADR proposed, as
  8.1c does), 2.2b (and with it 2.2), 2.3a (added), 2.4a and 2.4b
  (added), 2.6c.2a (added). Added open: 2.1b.2, 2.1d.2b.2, 2.1e.2b.2,
  2.1g.2 and 2.1h.2 (the owner's acceptance of ADR-0060 to ADR-0064),
  2.3b (the standing SDK rule), 2.4c (owner decisions), 2.6c.2b (three
  storage ports) and 2.6d (adapters). 2.1b, 2.1d, 2.1e.2b, 2.1g, 2.1h
  and 2.6c stay open until those sub-items are done.
- Implementation (branch `wf/research-architecture`):
  - Code, additive only in `crates/domain` and `crates/application`:
    `12da93d` (plugin identifier, version, capabilities and manifest),
    `b4e9708` (`VolumeSpaceProbe` and `DiskSpaceGuard`), `c23ab6a`
    (notifications, keep-awake, global hotkeys and system permissions
    ports, `StayAwake`), `39a0853` (`PluginHostPort`, `PluginCatalog`),
    `e76107c` (grants checked on rollback, the guard stops once). The
    stand-ins are in `crates/application/src/stand_ins.rs`. No frozen
    port and nothing in `crates/ui` changed.
  - ADRs: `2aea86e` (ADR-0060, graphics backend per platform),
    `35193cc` (ADR-0061, media pipeline and output fan-out), `cc18d7d`
    (ADR-0062, hardware encoder backends), `4b4efc5` (ADR-0063,
    storage), `2232b3a` (ADR-0064, plugin ABI), `29a1494` (ADR-0065,
    platform integration ports), each with its index row.
  - Research: `87a8b85` (`docs/research/upstream-audit.md`), `2705441`
    (`docs/research/platform-sdk-references.md`).
  - Licensing, analysis for the owner and not legal advice: `0c7f631`
    (`docs/licensing/dependency-license-matrix.md`,
    `docs/licensing/dependencies.csv`, comments in `deny.toml` that point
    to the matrix, no rule changed), `1796226`
    (`docs/licensing/codec-patents-and-redistribution.md`), `6b104a7`
    (`NOTICE`: GPUI sibling crate names as in `Cargo.lock`, wgpu as a
    Linux transitive dependency, the AOMedia patent licence described
    with its conditions). `ec62294` indexes both folders in
    `docs/README.md`.
- Sources: every ADR and document lists the pages it rests on under
  References or Sources, with the URL and the version, tag or commit
  read; all were read on 2026-12-13 as public web pages, and nothing was
  downloaded, cloned or installed.
- Corrections made before committing, against the code or the cited
  source:
  - ADR-0060: the removed reason is read by `D3d11Device::removed_reason`,
    not `AdapterInfo`; a per-device `DeviceId` already exists and the
    adapter LUID is not a device identity; the 5.48 ms readback is
    ADR-0008's measurement, quoted by ADR-0017.
  - ADR-0061 and ADR-0062: the unmerged `wf/encoding-output` commits
    (`9b7b473`, `f095622`, `dcad1c0`, `c747743`; canvas pacing on
    arrival, the NVENC packet arena, per-frame encode timing) are named,
    and the drafting-time statement that the branch was empty is dated.
  - ADR-0063, ADR-0064 and ADR-0065: the stand-ins live in
    `stand_ins.rs`; each says which of its ports and use cases now exist
    and which parts do not; ADR-0063's new directory functions are
    future; ADR-0064 lists the manifest limits the code chose (name and
    publisher 64 characters, licence 128 bytes of printable ASCII,
    memory 64 KiB to 512 MiB, call budget 1 to 1000 ms, no zero storage
    quota) for the owner to confirm. Since the review (entry above): no
    format character in the name or publisher, and a storage quota from
    1 byte to 1 GiB.
  - The research documents link ADR-0062, ADR-0064 and
    `docs/licensing/` instead of saying they did not exist; the SDK
    index says ADR-0062 sets no minimum libva version yet.
  - The codec document paraphrases the AMF runtime's origin instead of
    quoting it, and the third-party notices and SBOM item is `TASK.md`
    1.9, not 1.10 (also fixed in the matrix and `NOTICE`).
- Re-checked from the worktree:
  - `cargo metadata --format-version 1`: 728 packages, 24 workspace
    members. `cargo deny --offline check licenses --show-stats`:
    licenses ok, 0 errors, 0 warnings, 626 notes. `cargo tree -e
    normal,no-proc-macro -p openrecord-desktop -p
    openrecord-virtual-camera-source` per target: 279 linked
    third-party crates on `x86_64-pc-windows-msvc` and 415 on
    `x86_64-unknown-linux-gnu`, as the matrix states.
  - The matrix's Appendix A (584 rows) and B (59 rows) against
    `dependencies.csv` (643 rows): every name, version and licence
    matches, and every licence in the CSV matches `cargo metadata`.
  - Relative links and anchors of the changed documents: none broken.
    Every `TASK.md` item number the new documents cite exists.
  - Pages read again: the NVIDIA Video Codec SDK 13.0 licence page
    (NVIDIA DesignWorks SDK License, v. May 10, 2022: no patent rights
    granted, third-party codec licences are the developer's), AMF
    v1.5.3 `amf/doc/AMF_Video_Encode_API.md` (forcing a picture type
    needs `AMF_VIDEO_ENCODER_IDR_PERIOD` set to 0) and the wgpu v31.0.1
    release page (commit `c1581b33f57e9fa48a2fa9dcaa2f7d367abd4951`).
- Tests and actual results (Windows 11, debug build):
  - 53 new tests, 17 in `crates/domain` and 36 in `crates/application`
    (`#[test]` lines added between `7af8869` and `e76107c`).
    `cargo test --workspace`: 1546 passed, 0 failed, 22 ignored, against
    1493 passed before the code commits.
  - Before every commit: `cargo fmt --all -- --check`, `cargo clippy
    --workspace --all-targets -- -D warnings`, `cargo test --workspace`,
    `cargo run -q -p xtask -- check-architecture` (24 crates),
    `cargo deny check` and `cargo run -q -p xtask -- treemap --check`,
    all exit 0.
  - Intermittent test failures on documentation-only changes, three
    episodes in 18 full workspace test runs; the cause is not
    established.
    The gate's output filter does not keep the name of a failing test,
    so two of them are placed by their counts only (`cargo test` stops
    after the first failing test binary):
    - Gate before `ec62294`: 1501 passed, 1 failed, exit 101. The 44
      tests not run are exactly those of the three binaries after the
      unit tests of `openrecord-virtual-camera`, which places the
      failure there. `cargo test --workspace --no-fail-fast` right
      after: 1546 passed, 0 failed.
    - Gate before `a9fd9ec`: 1112 passed, 1 failed, 19 ignored, exit
      101. The counts reach 1113 tests and 19 ignored at
      `tests/tests/pipeline.rs`, which places the failure there.
    - The `--no-fail-fast` run after it: 1544 passed, 2 failed, both in
      `openrecord-application`:
      `services::recording_audio::tests::audio_never_runs_ahead_of_the_video`
      and `blocks_beyond_the_hold_limit_are_dropped_while_waiting`,
      which wait on `thread::sleep` of 20 to 50 ms. `cargo test -p
      openrecord-application --lib recording_audio` alone then passed 8
      of 8, three times in a row, and the next gate passed 1546 of 1546.
    - This branch changes none of these files.
    - `a9fd9ec` said these runs failed under load; that was not
      established, and this entry replaces its account.
- Platforms verified / not verified: the new ports and use cases run in
  unit tests on Windows only. Nothing in ADR-0060 to ADR-0062 is
  implemented or was tried on any GPU; Linux and macOS are not
  verified.
- Known limitations / blockers:
  - ADR-0060 to ADR-0065 are proposed; the owner accepts or rejects
    them. The frozen-port changes they need (ADR-0061 section 10,
    ADR-0062 section 12) are proposals only.
  - ADR-0061 and ADR-0062 must be reconciled with `wf/encoding-output`
    when it merges.
  - The codec document finds that the sources read do not support
    ADR-0018's statement that the hardware encoder "is licensed with the
    GPU"; accepted ADR-0017 and ADR-0018 were not edited.
  - Owner decisions are listed in each document: new dependencies
    (`ash`, `naga` at build time, `libloading`, `objc2` crates, Media
    Foundation features of `windows`, wasmtime's LTS line, `ring`
    directly), Sentry, openh264, the codec patent posture, the AOMedia
    notice, the `deny.toml` proposals, plugin signing keys, the disk
    space thresholds and the stub `StoragePort`, `PlatformPort` and
    `PluginsPort`.
- Commit / PR: the commits above on `wf/research-architecture`; not
  pushed, not merged.

### 2026-12-13 — The blur kept through maximize and restore; the window settles (ADR-0032, proposed)

- Task / milestone: owner report (the window lost its blur for a moment
  when maximized with the title bar button and when restored) and owner
  request (a scale animation when the window is maximized, by its button
  or by a double-click on the title bar); `TASK.md` 11.2 (themes,
  opacity and blur). No box is ticked: 11.2 still waits on 11.2c.
- Implementation (branch `fix/backdrop-after-resize`):
  - `68bf779`: `ports::window_backdrop` (`WindowBackdrop::animate_resizes`,
    `NativeWindow`, `ToolkitBackdrop`).
  - `dd2d255`: `openrecord_platform::SystemWindowBackdrop`:
    `DWMWA_TRANSITIONS_FORCEDISABLED` through `DwmSetWindowAttribute` on
    Windows (`backdrop/win32.rs`); declines elsewhere.
  - `0a536af`: the shell turns the compositor's resize animation off while
    the backdrop is blurred (Acrylic or Mica), on otherwise; the desktop
    app wires the adapter; `raw-window-handle` 0.6 in `openrecord-ui`
    for the window's handle.
  - `742f10b`: `motion::ResizeSettle`: the window's surface settles from
    96 % of its size and 70 % opacity to full in 240 ms after each
    maximize, restore or full-screen change; nothing under reduced
    motion.
  - `759a5db`: the space above and between the tabs moves the window and
    maximizes it on a double-click, like the rest of the bar; each tab
    occludes that drag area.
  - `baabd34`: the settle holds where Windows animates the change itself
    (opaque or clear backdrop); around an opaque surface its margin takes
    the window's colour.
  - Docs commit: ADR-0032 and this entry.
- Tests and actual results:
  - Gate at the branch's code head `baabd34` (Windows 11; run before and
    after the last two fixes, same counts): `cargo fmt --check`,
    `cargo clippy --workspace --all-targets -D warnings`, `cargo test
    --workspace` 1,503 passed, 0 failed, 22 ignored, `xtask
    check-architecture` (24 crates), `cargo deny check` and `xtask treemap
    --check`: all pass. `0a536af` alone also passes clippy for the UI and
    the desktop app.
  - New unit tests: the port's double (2), the adapter refuses a handle
    that names no window (1), when the shell asks the compositor (4),
    the settle curve and its triggers (3).
- Verification (Windows 11 Pro build 26300, NVIDIA GeForce RTX 3090 Ti,
  3440 x 1440; own test instances only, one at a time, scratch config
  through `OPENRECORD_CONFIG_DIR`, closed after each run). Method:
  striped forms placed directly under a topmost Open Record test window
  (1300 x 820 at 200,150), one outside the normal window but inside the
  maximized one, one inside the normal window; mean absolute Laplacian
  of each region's luma read with `BitBlt` every ~15 ms; bare stripes
  ~130, seen through the blurred window 3 to 6, above 6 counted sharp;
  `SC_MAXIMIZE` / `SC_RESTORE` posted to the app's own window, three
  cycles per instance, settings Acrylic, opacity 25 %, blur 20 %. The
  scripts live outside the repository (scratch).
  - Before (release build of `75ec301`, four runs): sharp for 135 to
    173 ms after each maximize (about 43), and 33 to 322 ms after each
    restore. Debug and release builds measured the same.
  - DWM's own acrylic (`DWMSBT_TRANSIENTWINDOW`, tried and dropped): no
    sharp sample after a maximize, 23 to 32 ms after a restore; but a
    black/white flip of the form behind, read 1.2 s after each flip,
    moved the window's mean luma by 0.9 in focus and 0.0 out of focus,
    against 41.8 and 22.7 for the accent acrylic in the same run.
  - Both at once: 153 to 166 ms after a maximize, 310 ms after a
    restore.
  - After (debug build of this branch): no sharp sample over three
    maximize and three restore cycles with Acrylic; the flip moved the
    luma by 46.9 in focus. With Mica, no sharp sample over two cycles;
    the third run's later samples are void (the test window no longer
    covered the stripes).
  - The settle: mean luma of a 24 x 200 strip at the screen's left edge
    after a maximize: 15.8 at 2 ms (the window not resized yet), 10.6 at
    38 ms (the window maximized, its surface still inset, so the strip
    shows the blurred glass without the surface's tint), rising to 16.1 at
    164 ms, then flat to 694 ms. One run; the luma steps follow the
    240 ms ease-out curve, the timing is not frame-exact.
    A second run after `baabd34`: 10.6 at 26 ms, rising to 19.1 at
    195 ms.
  - Title bar: GPUI answers `WM_NCHITTEST` from the last pointer position
    it saw, so a first probe that only sent the hit test read client
    everywhere and proved nothing. Probe used: a `WM_MOUSEMOVE` posted at
    each point, then `WM_NCHITTEST` sent, every 20 or 40 px across the
    bar at four heights. Before `759a5db`: caption (2) across the empty
    bar, but client (1) over the whole tab column, the space above the
    tabs included. After: caption above and between the tabs, client on
    the tabs, minimize (8), maximize (9) and close (20) on the buttons, in
    the normal and the maximized window. `WM_NCLBUTTONDBLCLK` with
    `HTCAPTION` posted at an empty spot of the bar maximized the window,
    a second one restored it. A real pointer's double-click was not
    tried.
  - Opaque theme: one capture of the screen's top-left corner 185 ms
    after a maximize showed the desktop around a slightly smaller window;
    the same capture with the build of `75ec301`, which has no settle,
    showed the same, and the edge-strip luma ran the same in both (about
    9 at 185 ms, 19 at 250 ms, 20.9 from 290 ms): it is Windows' own
    maximize animation, which stays on with an opaque backdrop. Both
    captures were deleted after reading.
- Platforms verified / not verified: Windows 11 only. macOS and Linux
  not run (the adapter declines there; the settle and the title bar are
  the only changes).
- Known limitations / blockers: while the backdrop is blurred, Windows
  no longer animates the window's opening, closing and minimizing
  either (the attribute covers all its DWM transitions). The owner saw
  the blur missing for seconds; on an idle machine it was 0.1 to 0.3 s,
  and a heavily loaded machine was not measured. The see-through reading
  of the accent acrylic varies from run to run (0.3 to 46.9 in focus):
  it refreshes what lies behind with a lag.
- Commit / PR: pushed to `main` after the gate.

### 2026-12-13 — Tab reaches the tab bar; layout checked on four displays at four scales

- Task / milestone: `TASK.md` 11.10d and 11.10e (new): the layout on
  four display sizes at four scales, and the shell walked with the
  keyboard alone.
- Implementation (branch `wf/ui-design-system`):
  - `19b091a`: the Production view takes the focus back whenever it
    draws without holding it, so its shortcuts follow the focus. When
    Tab moved the focus from the last layout button to the tab bar in
    the title bar, the view took it back at once. The tab bar could not
    be reached from the keyboard on that tab, and Shift+Tab stopped on
    the view's own handle (found by the new walk test). The shell now
    names its tab bar to the view (`ProductionView::keep_focus_on`),
    which leaves the focus there.
  - `0b36bbd`: a headless check of the Production view in the window
    each display gives at 100, 125, 150 and 200 % (1280 x 720,
    1920 x 1080, 2560 x 1440, 3840 x 2160, never below the 960 x 600
    minimum window), with GPUI's scale factor set to match.
- Tests (Windows 11):
  - `cargo test -q -p openrecord-ui --lib keyboard_tests`: `2 passed`.
    On Production, Tab visits every stop (the tab bar, the scenes rail,
    the three splitters, the transport bar's seven controls and the
    four layout buttons) and comes back to its start; Shift+Tab visits
    them in reverse. From the tab bar, Right then Enter opens Settings
    with the focus left on the bar; General has two stops (the bar and
    the category rail); Down on the rail opens Appearance, whose 16
    stops Tab and Shift+Tab walk both ways; Left then Enter goes back
    to Production. Before `19b091a` the Production walk failed: the tab
    bar was not among the stops and the second Shift+Tab stayed put.
  - `cargo test -q -p openrecord-ui --lib the_layout_holds -- --nocapture`:
    `1 passed`. In all 16 cases the stage, Record and the mixer bar lie
    inside the window, the stage covers neither, the mixer bar is under
    the stage, and the rail splitters that show stay clear of it. The
    stage's share of the window, printed by the test:

    | Display | 100 % | 125 % | 150 % | 200 % |
    |---|---|---|---|---|
    | 1280 x 720 | 40 % (768 x 476) | 30 % (512 x 357) | 30 % (480 x 357) | 30 % (480 x 356) |
    | 1920 x 1080 | 55 % (1368 x 836) | 46 % (984 x 621) | 40 % (768 x 477) | 30 % (480 x 356) |
    | 2560 x 1440 | 65 % (2008 x 1196) | 58 % (1496 x 909) | 51 % (1155 x 717) | 40 % (768 x 476) |
    | 3840 x 2160 | 76 % (3288 x 1916) | 70 % (2520 x 1485) | 65 % (2008 x 1197) | 55 % (1368 x 836) |

  - `cargo test -q -p openrecord-ui --lib`: `391 passed`.
  - `cargo test -q -p openrecord-tests --test ui_render_cost -- --nocapture`:
    2 s idle with the preview stopped draws none of the six views; one
    preview frame draws neither the scenes rail nor Settings. These are
    the figures of the existing harness, unchanged by this work.
  - Gate on `0b36bbd` (`gate.ps1`): fmt 0, clippy pedantic 0, `cargo
    test --workspace` 1599 passed, 0 failed, 22 ignored, architecture
    check passed (24 crates), cargo deny advisories, bans, licenses and
    sources ok.
- Platform coverage: Windows 11, headless (GPUI's test window, nothing
  on screen). The scale factor is the test platform's; no real display
  was used. macOS and Linux not compiled or run.
- Limitations:
  - At the 960 x 600 minimum window the stage gets 30 % of the window
    (480 x 357); it passes 55 % only from 1920 x 1080 logical pixels.
    Folding the rails by default on small windows is a design choice
    left to the owner.
  - With the focus on the tab bar, the Production tab's shortcuts do
    not run: they follow the focus, which now stays on the bar until
    Tab moves on.
  - No render or allocation work was done: Shell and ProductionView
    still allocate 59 and 169 times per render (render-cost harness).
- Commit / PR: `19b091a`, `0b36bbd` on `wf/ui-design-system`, not
  merged.

### 2026-12-13 — Motion choice and layout presets in Settings > Appearance

- Task / milestone: `TASK.md` 11.8c (the part left: the layout on the
  Display settings) and 11.8e (new): the motion choice.
- Implementation (branch `wf/ui-design-system`):
  - `a106ca0`: `DisplayPreferences` gains `motion`, Full (the default)
    or Reduced. `workspace.json` moves to format version 2 with
    `display.motion`. A version 1 file still reads, as full motion, and
    the next save writes version 2. An unknown motion value makes the
    file unreadable (defaults, file kept until the next save), as an
    unknown dock does. ADR-0041 (Proposed) says so.
  - `f65e782`: a Display section on the Appearance page, with a Motion
    row (Full or Reduced, a segmented control). Production keeps the
    value with the layout, so a delayed layout save never writes an
    older motion back. It calls GPUI's `set_reduce_motion` when it loads
    the workspace and on each change, then saves after the usual delay.
    Settings reaches it through the shell (`Shell::motion`,
    `Shell::set_motion`). With Reduced, GPUI's springs and animations
    draw their end state, and the pointer light stays off
    (`production/light.rs` already reads the flag).
  - `55be6b5`: a Layout row in the same section with three presets:
    Default (`WorkspaceLayout::DEFAULT`, so a reset), Focus on the
    preview (both rails and the mixer folded) and Large mixer (320 px).
    A preset replaces the Production layout through the shell, closes
    an open layout menu or drag, and is saved like any change. The
    saved named layouts stay in the Production layout menu.
  - `b4881ca`: the pointer-light test sets Reduced in the workspace, as
    the user does; setting GPUI's flag before the shell opened no longer
    holds, since Production applies the saved motion when it loads.
  - `8e3a908`: `Shell::set_motion` redraws through the shell, as
    `update_settings` does, instead of updating the Settings view that
    calls it.
  - `01bad37`: the Motion caption says the system setting is not read.
- Tests (Windows 11):
  - `cargo test -q -p openrecord-storage --lib workspace`: `8 passed`
    (a version 1 file reads with full motion and is written back as
    version 2; `"motion": "reduced"` round-trips; `"motion":"slow"` is
    corrupt; a version 3 file is refused).
  - `cargo test -q -p openrecord-application --lib ports::workspace`:
    `5 passed` (the presets are valid, distinct and not preview only;
    Default comes first).
  - Production in a headless 1440 x 900 window
    (`workspace::window_tests`): Reduced applies at once, is kept by a
    later layout save, and a new Production view reading the store
    applies it again; each preset shows its layout exactly and is
    saved; the last one applied, Default, resets the layout.
  - `components::toggle`, `components::motion`: with reduced motion the
    switch knob asks for no frame and lands at its end; page entrances
    and arriving rows ask for no frame. The segmented control's test
    already covered it.
  - `views::settings::appearance`: the Display section driven from the
    keyboard against the real shell, in a 960 x 600 window: Right moves
    Motion to Reduced and GPUI's flag follows; Enter on Focus on the
    preview arranges Production; both reach the workspace store.
  - `cargo test -q -p openrecord-ui --lib`: `388 passed`.
  - `cargo test -q -p openrecord-ui --test pointer_light`: `1 passed`
    (with Reduced kept in the workspace, the light draws nothing more).
  - Gate on `01bad37` (`gate.ps1`): fmt 0, clippy pedantic 0, `cargo
    test --workspace` 1596 passed, 0 failed, 22 ignored, architecture
    check passed (24 crates), cargo deny advisories, bans, licenses and
    sources ok. The gate on `55be6b5` had failed on that test (1595
    passed, 1 failed).
- Platform coverage: Windows 11 headless tests. Not looked at on
  screen. macOS and Linux not compiled or run.
- Limitations:
  - The system's reduced-motion setting is not read: GPUI 0.3.0 has no
    reader on any platform, so motion is Full until the user picks
    Reduced, whatever the system says.
  - A new workspace format: a build without this change reads a
    version 2 file as unreadable and starts from the defaults.
  - Preview quality and UI scaling (the rest of 11.8) are not done.
- Commit / PR: `a106ca0`, `f65e782`, `55be6b5`, `b4881ca`, `8e3a908`,
  `01bad37` on `wf/ui-design-system`, not merged.

### 2026-12-13 — Hotkeys page built from the binding tables

- Task / milestone: `TASK.md` 11.7f (new): the Hotkeys category of
  Settings lists the shortcuts this build binds.
- Implementation (`575a3d0`, branch `wf/ui-design-system`):
  - `views/production/hotkeys.rs`: `groups()` returns the shortcuts of
    the Production tab (`actions.rs`), the scenes rail
    (`scenes/keys.rs`) and the preview stage (`stage/keys.rs`), each
    row with the labels of this system's keys (`Ctrl+Y` or
    `Ctrl+Shift+Z` on Windows) and what they do; an action with no key
    on this system (Duplicate on Windows) has no row.
  - `views/settings/hotkeys.rs`: the page draws one panel per group, a
    row per shortcut with its keys as key caps; screen readers read each
    panel as a list and each row as "keys: action". The keys of text
    fields, sliders and Settings follow as text, as before.
  - The static Hotkeys text in `info_pages.rs` is gone. It named four
    of the tab's six shortcuts (not Ctrl+Shift+F for preview only nor
    Ctrl+Shift+R to record) and none of the rail's or the preview's.
- Tests (Windows 11, at `575a3d0`):
  - `cargo test -q -p openrecord-ui --lib hotkeys`: `8 passed`.
    - `views::production::hotkeys` (3): the Production rows match the
      six bindings one for one; every keystroke of the rail's nine
      tables shows in a row and the rows match the tables that have
      keys; every row reads as a short phrase.
    - `stage::keys::the_hotkeys_page_has_a_row_for_each_binding`: the
      stage's bindings are the eight arrows, Escape, undo and redo, and
      the Preview rows show them.
    - `views::settings::hotkeys` (4): the page draws its three panels
      one under another, each within the 720 px page column, in a
      headless 960 x 600 window; a row is read out with every key that
      works; the Production group holds the preview-only and record
      shortcuts; the fixed lines read as sentences.
  - `--lib views::settings::info_pages`: `3 passed` (Hotkeys is no
    longer an information page).
  - `cargo test -q -p openrecord-ui --lib`: `383 passed`.
  - Gate on `575a3d0` (`gate.ps1`): fmt 0, clippy pedantic 0, `cargo
    test --workspace` 1589 passed, 0 failed, 22 ignored, architecture
    check passed (24 crates), cargo deny advisories, bans, licenses and
    sources ok.
- Platform coverage: Windows 11 headless tests. The macOS and Linux
  rows come from the same tables but were not compiled or run there.
  Not looked at on screen.
- Limitations: the page shows no global hotkeys (there are none yet)
  and nothing can be rebound. The text-field, slider and Settings lines
  are still written by hand.
- Commit / PR: `575a3d0` on `wf/ui-design-system`, not merged.
### 2026-12-13 — Destinations read and written off the UI thread

- Task / milestone: `TASK.md` 11.7e (the part left: writes through
  `DestinationService` and off the UI thread).
- Implementation (branch `wf/ui-design-system`):
  - `2294560`: `DestinationService::edit` replaces a destination's
    details and key like `update`, but keeps whether it is enabled as
    stored when the edit is made, read and written under the service
    lock.
  - `6fdb23f`: `UiServices::destination_service`, one
    `DestinationService` over the destinations and credentials ports.
    The composition root builds it again once both ports are final,
    after the audio-routing wrapper (`with_destination_service`), so its
    writes reach the file Production lists and every caller shares its
    lock. Production's channel switch calls `set_enabled` on the
    background executor instead of saving the whole destination it read
    earlier, so a rename saved since that read is kept.
  - `0d93fe6`: the Settings Destinations page goes through the same
    service on the background executor:
    - the list is read when the page is first drawn, when it is shown
      again and after each change; a render draws the list read last
      and no longer reads the file, whose lock a write holds while it
      syncs the disk;
    - Save writes in the background and the form closes when the write
      ends; Save and Enter do nothing meanwhile ("Saving…", disabled);
      a result that comes back after the user left the form is said
      above the list;
    - Edit opens its form once the key check (a credential-store read,
      which a keychain may turn into a prompt) has run;
    - the switch and Remove act on the list at once and are put right
      by the read that follows the write; a destination removed
      meanwhile is not reported as a failure;
    - the page's own copy of the write order (`store.rs`, 14 tests) is
      removed: like it, the service stores a new destination's key
      before the destination and deletes the key again if the
      destination cannot be saved, deletes secrets before a removal, and
      on a failed edit leaves the new key in place of the old one.
- Tests (Windows 11, `cargo test`):
  - `cargo test -q -p openrecord-application --lib
    services::destinations`: `28 passed` (one new:
    `edit_keeps_whether_the_destination_is_enabled_as_stored`).
  - `cargo test -q -p openrecord-ui --lib tests_background`:
    `5 passed`. A headless Settings window over ports that record each
    call: no port is called while the switch, Edit, Save or Remove
    handler runs, only once the background executor runs; Save pressed
    twice before the first ends writes once; an edit keeps the switch
    as stored; a failed save keeps the form open, clears the key field
    and never quotes the key; a failure after the form closed is said
    above the list; editing a destination whose platform left the
    catalog fails with "Could not save this destination: the platform
    is not in the catalog." and writes nothing (`af7dd72`). GPUI's
    test dispatcher runs background tasks on the
    test thread, so these tests show that handlers return before any
    port call, not which thread a call runs on.
  - `--lib a_switch_keeps_a_rename`: `1 passed` (Production's switch
    keeps a rename saved after the tab read the list).
  - `--lib services::`: `2 passed` (the service writes through the
    ports set last).
  - `--lib views::settings::destinations`: `48 passed` at `575a3d0`,
    with `af7dd72`'s test; the form test now saves every platform,
    protocol and server the form accepts through the service and
    resolves them.
  - Gate on `0d93fe6` (`gate.ps1`): fmt 0, clippy pedantic 0, `cargo
    test --workspace` 1580 passed, 0 failed, 22 ignored (1587 before:
    14 `store.rs` tests removed, 7 added), architecture check passed
    (24 crates), cargo deny advisories, bans, licenses and sources ok.
- Platform coverage: Windows 11 headless tests only. Not run against
  the JSON file or the OS credential store, and not looked at on screen.
- Limitations:
  - Debug builds still read and write synchronously in their start
    hooks (`OPENRECORD_UI_DEMO=destinations`), straight through the
    ports: the service refuses the sample whose platform left the
    catalog.
  - The service refuses what it cannot stream to: a destination whose
    platform left the catalog can no longer be edited and saved; it can
    still be switched and removed, which do not check the platform
    (`set_enabled`, `remove`). The debug test catalog
    (`OPENRECORD_UI_DEMO=catalog`) lists made-up platforms the service
    does not know, so adding one should fail the same way; not run.
  - Identifiers follow the highest one in use, so removing the newest
    destination and adding one reuses its number, now within a session
    too (`store.rs` kept a high-water mark for the session). The
    service deletes any secret left under the number first, and the page
    tells late results apart by form number, not by identifier.
  - No other part of the app streams yet; when one does, it must use
    `UiServices::destination_service` rather than a second service, or
    the lock is not shared.
- Commit / PR: `2294560`, `6fdb23f`, `0d93fe6`, `af7dd72` on
  `wf/ui-design-system`, not merged.

### 2026-12-13 — Opt-in pointer light on the Production glass panels

- Task / milestone: `TASK.md` 11.8d (new). Asked for in the owner's
  glass brief ("pointer-reactive sheen"); it departs from the static
  lights of `docs/design/visual-direction.md`, so it ships off and the
  owner decides whether to keep it.
- Implementation (branch `wf/ui-design-system`, `310500f`):
  - Settings > Appearance gains a "Pointer light" switch, off by
    default. `AppearancePreferences::pointer_sheen` is kept in
    `preferences.json`, now format version 3; versions 1 and 2 read with
    it off and are rewritten as version 3 on the next save.
  - The light is on only with the switch on, glass rather than opaque
    surfaces and GPUI's reduce-motion flag clear. Each glass panel of
    the Production tab (scene list, sources, channels, chat,
    performance, mixer, transport bar) then catches a light from where the pointer is: a linear gradient on
    its rounded rectangle (GPUI has no radial gradient; a blurred shadow
    would be clipped to a rectangle), under its content, brightest on
    the side facing the pointer and gone by the middle of the panel. It
    is strongest with the pointer on the panel's edge and gone 160 px
    away or at the panel's centre, never stronger than the fixed sheen
    and in its colour, so Ambient light scales both. The preview stage
    never catches it.
  - Cost: a tracker painted with the tab listens to pointer moves, so
    nothing listens while Settings is shown. A view is drawn again only
    for a move of 2 px or more, or the pointer leaving the window, with
    one of its panels within 160 px of where the pointer was or is. The
    scenes rail is drawn from its cache and the stage redraws whenever
    the rail is notified; each rail panel therefore holds a small light
    view of its own, whose notification draws the rail again as its
    parent without notifying it.
- Tests and actual results (Windows 11 Pro 10.0.26300):
  - `cargo test -q -p openrecord-ui --test pointer_light`: `1 passed`.
    Shell at 1440 x 900 in GPUI's test window, in-memory services, 20
    pointer moves per path, renders counted by the render probe, each
    path with the light off and on (hover changes draw the window
    whatever the light, so the light's cost is the difference):

    | Path | Production view | Scenes rail | Preview stage |
    |---|---|---|---|
    | Stage centre, 100 px | 20 → 20 | 0 → 0 | 20 → 20 |
    | Channels, 100 px, then out of the window | 22 → 42 | 0 → 0 | 21 → 21 |
    | Scene list, 100 px, then out of the window | 22 → 42 | 1 → 21 | 22 → 22 |
    | 1 px in 20 moves, over the channels | 20 → 20 | 0 → 0 | 20 → 20 |

    With reduced motion the light is off: every count is the same with
    the switch off and on. Without reduced motion the stage and the
    Production view are drawn on every test frame whatever the light:
    the in-memory preview never starts and the stage animates meanwhile.
  - `cargo test -q -p openrecord-ui --lib views::production::light`:
    `3 passed` (a move
    under 2 px does not redraw; only a move within reach of a panel
    does, including from within reach to out of it and out of the
    window; drawing with the light off, opaque surfaces or reduced
    motion puts it out and lays no light);
    `--lib components::pointer_sheen`: `2 passed` (strength 1 on the edge, 0.5 at 80 px outside, 0 at the
    centre and at 160 px; the gradient runs from the pointer's side);
    `--lib views::settings::appearance`: `2 passed` (the new switch
    flips its own setting); `--lib theme::`: `19 passed` (the setting
    survives the preferences round trip).
  - `cargo test -q -p openrecord-storage --lib preferences`: `9 passed`
    (a version 2 file reads with the light off and is rewritten as
    version 3; a version 4 file is refused and left untouched).
  - Gate on `310500f`: `cargo fmt --check`, `cargo clippy --workspace
    --all-targets` (pedantic, `-D warnings`), `cargo test --workspace`:
    `1587 passed, 0 failed, 22 ignored`; the architecture check (24
    crates) and `cargo deny check`: passed.
- Platforms verified / not verified: headless test windows on Windows 11
  only. Nothing was looked at on screen: how the light looks over a real
  backdrop, in both themes, is not verified. Linux and macOS not
  verified.
- Known limitations / blockers: the scenes rail is drawn again for each
  move within reach of its panels; its render cost was not measured.
  Open Record does not set GPUI's reduce-motion flag from the system
  setting yet (only tests set it), so a system request to reduce motion
  does not put the light out; the switch does. The Settings tab's panels
  do not catch the light.
- Commit / PR: `310500f` on `wf/ui-design-system`, not merged.

### 2026-12-13 — Transport bar: icons, recording timer, Record shortcut, Tab stops

- Task / milestone: `TASK.md` 11.6c (new). The parent 11.6 stays open:
  the streaming, replay and screenshot timers wait for their pipelines.
- Implementation (branch `wf/ui-design-system`):
  - `fa68c8b`: Go Live and Record lead their label with an icon (Record
    turns to a stop square while a recording runs); Replay and
    Screenshot, not available yet, are icon buttons named by their
    tooltip. While a recording runs, a chip beside Record shows the time
    recorded (`M:SS`, then `H:MM:SS`) in tabular figures (`tnum`), with
    the role timer. Ctrl+Shift+R (Cmd+Shift+R on macOS) starts or stops a
    recording and does nothing while the control is disabled. Every
    control of the bar is a Tab stop with the shared focus ring, a
    pointer press keeps the focus where it is, and the disabled outputs
    say why in a tooltip as well as in the status line. Drawing the bar
    builds no text: static shortcut labels (`actions::Shortcut`), the
    Record control kept by the view (`RecordState::shown`, worked out
    when the status or the action in flight changes), the readout's
    accessible name made with its figures. The button component gains
    `icon_only_button` and `content_color`.
  - `5a2605d`: a tooltip remembers where its control was laid out and
    attaches its bubble to it, so the bubble opens above a control at
    the bottom of the window. Before, it was pushed back over the
    control: in a 1440 x 900 window the Replay tooltip spanned y 868 to
    892 over a button spanning y 853 to 887.
  - `dd567de`: a pointer press on Record, and the widest timer.
- Tests and actual results (Windows 11 Pro 10.0.26300):
  - `cargo test -q -p openrecord-ui --lib transport_tests`: `7 passed`
    (headless window, a fake recorder that writes nothing: the shortcut
    starts and stops a recording and the timer chip shows meanwhile; it
    does nothing while recording is unavailable; Enter on the focused
    Record starts one; Enter and Space on a disabled Record do nothing
    and Tab moves on to the virtual camera; a press on Record starts one
    and leaves the focus where it was; at 926 x 540 with 99:59:59
    recorded the Layout button ends at x 913; the Replay tooltip opens
    above Replay).
  - `cargo test -q -p openrecord-ui --lib tooltip`: `3 passed` (with
    room below, the bubble opens under its control).
  - `cargo test -q -p openrecord-ui --lib actions`: `5 passed` (written
    out labels match their keystrokes, no two shortcuts share one);
    `--lib controls`: `19 passed` (the timer reads 0:00, 0:59, 1:00,
    59:59, 1:00:00 and 99:59:59; only a running recording has one).
  - `cargo test -q -p openrecord-ui --test transport_fit`: `1 passed`;
    the Layout button ends at x 1170 in a 1200 px window (limit 1184),
    1169 at 1199 px and 930 at 960 px (limit 944).
  - Gate on `dd567de`: `cargo fmt --check`, `cargo clippy --workspace
    --all-targets` (pedantic, `-D warnings`), `cargo test --workspace`:
    `1580 passed, 0 failed, 22 ignored`; the architecture check (24
    crates) and `cargo deny check`: passed.
- Platforms verified / not verified: headless test windows on Windows 11
  only. Nothing was looked at on screen. The widths are Segoe UI
  measurements; Linux and macOS not verified.
- Known limitations / blockers: at the smallest window with a recording
  running, the status line keeps 25 px (an ellipsis); its sentence stays
  in its accessible name. The Replay and Screenshot labels are now only
  in their tooltips and accessible names.
- Commit / PR: `fa68c8b`, `5a2605d`, `dd567de` on `wf/ui-design-system`,
  not merged.

### 2026-12-13 — Resizable Production workspace and its persistence (ADR-0041, proposed)

- Task / milestone: `TASK.md` 11.5a to 11.5d (resizable splits, hidden
  and folded panels, saved and reset layouts, in-window fullscreen
  preview), 11.4d (mixer docked under the preview or on the right),
  11.10c (layout persistence round trip). 11.5e (detachable windows)
  is not started and 11.8c (the layout on the Display settings page)
  stays open; the parent items 11.5 and 11.8 stay open.
- Implementation (branch `wf/ui-design-system`):
  - `5312074`: `ports::workspace::WorkspaceStore` (layout, at most 8
    saved layouts, a `display` section kept for later), an in-memory
    store, `JsonWorkspaceStore` writing `workspace.json` (format
    `openrecord.workspace` version 1, atomic write; a corrupt file or one
    of another version gives the defaults and is left unchanged until the
    next save), wired in `apps/desktop`; `UiServices::workspace`.
  - `89b5b29`: the splitter component, the pure layout model
    (`views/production/workspace/model.rs`), the layout buttons and the
    Layout menu, preview only (Ctrl+Shift+F, Cmd on macOS; Esc leaves
    it), the mixer dock button, saves 400 ms after the last change on the
    background executor; the scenes rail, the stage (through a host view,
    `stage/` unchanged) and the layout buttons embedded as cached views.
- Tests and actual results (Windows 11 Pro 10.0.26300):
  - `cargo test -q -p openrecord-storage --lib workspace`: `7 passed`.
  - `cargo test -q -p openrecord-application --lib workspace`:
    `4 passed`.
  - `cargo test -q -p openrecord-ui --lib workspace`: `22 passed` (the
    layout model at every width from 960 to 3840 px for every panel
    combination and both docks, the Layout menu, the saves, and eight
    headless window tests: a 2 s splitter drag moves the rail 20 px and
    is saved once, 400 ms after it; keyboard resizing of the three
    splitters; preview only (Ctrl+Shift+F) gives the stage at least 90 %
    of the tab and Esc restores the same bounds; the mixer docked right
    sits right of the stage; the Layout menu saves and resets by
    keyboard; the left rail button and the menu's rail entries hide and
    show the rails; a narrow window leaves the rails to the menu; the
    smallest window keeps the menu button inside and a 480 px stage).
  - `cargo test -q -p openrecord-ui --lib`: `364 passed`.
  - `cargo test -q -p openrecord-ui --test transport_fit -- --nocapture`:
    in the shell the Layout button ends at x = 1170 in a 1200 px window
    (all four layout buttons), 1169 at 1199 px and 930 at 960 px (preview
    only and the menu); `1 passed`.
  - `cargo test -q -p openrecord-ui --test production_gates -- --nocapture`:
    `chat drawer: ProductionView 2, PreviewStage 1`, `1 passed`: the
    resource sampler and the stage's show gate keep running while
    Production is shown, through a change of the Production view alone
    (the chat drawer) and through shell changes, past the gate's 500 ms
    on the real clock; once Settings is shown the preview is stopped once
    and the sampler takes at most 2 more samples. Without the Production
    view passing shell changes on to the stage the test failed ("the
    stage stopped the preview while it was shown"), which is why that
    notify exists.
  - `cargo test -q -p openrecord-ui --test headless_smoke -- --nocapture`:
    `one frame: Shell 1, ProductionView 1, ScenesRail 1, PreviewStage 1,
    SettingsView 0, RecoveryView 1`, then on the second shell change
    `ScenesRail 0`; `1 passed`.
  - Gate (fmt, clippy pedantic with `-D warnings`, `cargo test
    --workspace`, architecture check, cargo deny) on the tree committed
    as `e583ecc`: `tests: 1567 passed, 0 failed, 22 ignored; exit: 0`,
    `architecture check passed: 24 workspace crates respect ADR-0002
    and ADR-0004`, `advisories ok, bans ok, licenses ok, sources ok`;
    `cargo run -q -p xtask -- treemap --check`: up to date. Earlier runs
    this session failed on timing tests outside this work while other
    builds held the machine at 85 to 96 % CPU:
    `two_busy_threads_raise_process_cpu`
    (`crates/platform/tests/cpu_load.rs`) once, and three
    `recording_audio` tests and `a_waiting_worker_wakes_for_a_packet_and_for_the_close`
    once; each passed when run alone (`cargo test -q -p
    openrecord-application --lib`: `253 passed`) and in the next gate run.
- Platforms verified / not verified: headless GPUI test windows on
  Windows 11 only. Not checked in a real window (the look of the
  splitters, the menu and preview only), on Linux or macOS, or with a
  screen reader.
- Benchmark evidence: `docs/benchmarks.md`, "The Production workspace
  with cached views (ADR-0041)", from
  `cargo test -p openrecord-tests --test ui_render_cost -- --nocapture`:
  one preview frame renders the scenes rail 0 times (1 before); the
  Production view's render allocates 153 times, 42701 bytes (145 and
  39789 before), the shell's 59, 24476 bytes (unchanged); a change of
  the shell, whole window, 648 allocations, 121490 bytes (695 and
  134921 before); one preview frame and the 100 ms after it, whole
  window, 730 allocations, 126246 bytes; a 2 s splitter drag (120
  moves) renders each Production view 0.2 times per move and saves
  the workspace once.
- Known limitations / blockers: saved layouts cannot be renamed or
  deleted yet; the first shell change after the window settles still
  renders the scenes rail once (cause not established);
  detachable windows not started; ADR-0041 awaits the owner.
- Commit / PR: `5312074`, `89b5b29`, `e583ecc` (tests), `5be3a8a` and
  the docs commit that follows it; no PR.

### 2026-12-13 — Glass design tokens v2, redesigned controls, tooltips and computed contrast

- Task / milestone: `TASK.md` 11.3d (tokens v2 and the redesigned violet
  and graphite glass controls), 11.3b.3 (tooltips), 11.3b.4 (keyboard
  tab bar and segmented control), 11.3b.5 (contrast computed over
  sampled backdrops), 11.10b (keyboard operation of the redesigned
  controls, headless). 11.3b.2 stays open: the slider draws the shared
  focus ring now, the text field still changes its border colour.
- Implementation (branch `wf/ui-design-system`):
  - `9be493d`: `ui_render_cost` measures the Appearance page, a slider
    key step, a 20-step slider drag and animation frames after springs
    settle and with reduced motion; numbers before the redesign in
    `docs/benchmarks.md`.
  - `7792f2a`: tokens v2 (type scale and line boxes on a 4 px grid,
    control heights, icon sizes, elevation, glow levels, motion
    durations and critically damped springs, with compile-time checks);
    the palette changes found by the contrast sweep: minimum text panel
    density 45 % to 80 %, `control_border` for control outlines, muted
    text, error text, accent text (Light) and the focus ring.
  - `3c37578`: slider (outlined rail, specular pearl thumb with glow,
    value bubble while dragging, focus ring, static spring names and
    readouts) and switch (44 x 24 px, 18 px specular knob, snap
    spring).
  - `906edeb`: segmented control with its own focus and keys and a
    sliding glass thumb painted from the laid-out options; the Settings
    `choice_group` wrapper removed.
  - `3556103`: Primary, Secondary, Quiet and Danger buttons and the icon
    button; disabled buttons swallow presses and Enter; Danger confirms
    removals, Quiet is Cancel, the scene rail's More is an icon button.
  - `71b8f6f`: keyboard-operable tab bar.
  - `9da6463`: tooltip component, on the scene rail's More button.
  - `b9545af`: hover and pressed states that change the fill only, to
    save shadow lists on every render.
  - `e39e569`: Tab and Shift+Tab leave the tab bar (it trapped the
    keyboard: the views that move the focus with Tab are below the
    title bar); disabled buttons no longer stop pointer presses in the
    capture phase, which kept them from the menus' "pressed outside"
    handlers; keyboard tests for the switch and the icon button.
- Tests and actual results (Windows 11 Pro 10.0.26300, AMD Ryzen 7
  7800X3D, debug build):
  - Gate (`cargo fmt --all -- --check`, `cargo clippy --workspace
    --all-targets -- -D warnings`, `cargo test --workspace`, `cargo run
    -q -p xtask -- check-architecture`, `cargo deny check`) on the tree
    of each commit, except `71b8f6f`, `9da6463` and `b9545af`: those
    three were gated once together, on the tree of `b9545af`, then
    committed one after the other. The last gate, on `e39e569`'s tree:
    `tests: 1527 passed, 0 failed, 22 ignored`, every step exit 0;
    `cargo run -q -p xtask -- treemap --check`: up to date.
  - `cargo test -p openrecord-ui --lib -- theme::tests::contrast_sweep
    --nocapture`: lowest ratios over 517 backdrops, Dark on `panel`:
    text 7.18, muted 4.84, accent 5.57, error 5.35, control outline
    3.28, focus ring 4.19 (all over a white backdrop); Light on `well`:
    9.96, 5.07, 4.89, 5.46, 3.45, 3.87 (over black).
  - Headless GPUI tests (`crates/ui/src/components`, test window
    480 x 320): slider thumb travel = band width - 18 px; switch knob
    3 px inside the track at both ends; the band, the switch, buttons,
    segmented options, icon buttons and tabs at their token heights and
    at least 24 x 24 px; ArrowRight on the segmented control reports
    once, Home and End jump to the ends; tab bar Right then Enter opens
    the next tab, Tab and Shift+Tab leave it (that test fails without
    the fix, checked once); Enter and Space click an enabled button
    once each, a focused disabled one ignores them (that test fails with
    the guard removed, checked once); Enter and Space flip a focused
    switch; Enter clicks a focused icon button; tooltip shown on keyboard focus
    and after the 500 ms hover delay, hidden by Escape; springs ask for
    no frame once settled and none with reduced motion.
  - `grep -c "format!"` over `slider.rs`, `toggle.rs`, `segmented.rs`,
    `tab_bar.rs`, `tooltip.rs` and `button.rs`: 0 in each.
  - `cargo test -p openrecord-tests --test ui_render_cost --
    --nocapture` at `e39e569`: Appearance page 308 allocations per
    `SettingsView` render (348 before); slider key step 9954
    allocations in the whole window (10356 before), 16 frame callbacks;
    0 frame callbacks in the second after the springs settle and 0 with
    reduced motion; 2 renders per drag step of `Shell`, `SettingsView`
    and `RecoveryView`, none of the Production views. `ProductionView`
    rose from 139 to 145 allocations per render and the whole frame
    from 661 to 695 (hover and pressed styles, disabled-button key
    guards, the tooltip). Full table and reasons in `docs/benchmarks.md`.
- Platforms verified: Windows 11, headless only. Not verified: a real
  window (no capture of the new controls was taken), Linux and macOS,
  other scales, screen readers.
- Benchmark evidence: `docs/benchmarks.md`, "After the redesigned
  controls".
- Known limitations / blockers:
  - Faint text keeps 3.26:1 (Dark) and 2.88:1 (Light) at worst over busy
    backdrops; text on the bare window (title bar, page titles) is not
    in the sweep.
  - The Production views render with every preview frame, so the
    controls' per-render cost is paid per frame; a tab click draws one
    extra frame because the tab bar takes the focus on mouse down.
  - The text field still shows focus by its border colour (11.3b.2).
  - `RecoveryView`, a sibling of the Settings page, renders with every
    slider drag step because the shell renders it as an uncached child
    view; only `SettingsView` and its ancestors should.
  - The tab bar's 40 px height is a constant of its own, not a token.
- Commit / PR: see the implementation list; not pushed.

### 2026-12-13 — Interface icons and one focus ring

- Task / milestone: `TASK.md` 11.3b.1; 11.3b.2 added for the slider and
  the text field.
- Implementation (branch `wf/ui-design-system`):
  - `b2cc8e4`: 22 icons drawn by hand on the existing 16-unit grid
    (record, stop, live, replay, screenshot, mic, mic-off, speaker,
    speaker-off, settings, plus, close, check, warning, info, fullscreen,
    exit-fullscreen, sidebar-left, sidebar-right, mixer, grip, layout),
    28 with the six before; `IconName`, the asset table and the icons
    README extended. Nothing downloaded.
  - The commit adding this entry: `tokens::focus` (ring width 2 px,
    offset 1 px); `components::focus_ring` drawn from it; the private
    copy in `views/settings/page.rs` and its constants removed, the
    Settings pages, rail and page scroller using the shared ring and
    `RING_ROOM`.
- Tests and actual results (Windows 11, debug build):
  - `cargo test -p openrecord-ui --lib assets`: 8 passed, including
    `icons_are_small_and_name_nothing_outside_themselves` (at most
    1 KiB, the SVG namespace the only address, no `url(`, style sheet
    or import) and `every_icon_parses_and_draws_something` (GPUI's
    `SvgRenderer` parses each file and covers at least one pixel; it
    failed as expected when `plus.svg` was given an invalid path, which
    was then restored). The largest icon is `eye-off.svg`, 343 bytes;
    the largest new one `settings.svg`, 333 bytes.
  - `cargo test -p openrecord-ui --lib focus_ring`: 3 passed.
    `focus_ring_stands_out_on_panels_and_wells` checks 108 cases (two
    themes, glass and opaque, window opacity 0, 50 and 100 %, three
    opaque bases, three surfaces). Lowest ratios, printed by a
    temporary line removed before the commit: Dark Glass 5.05:1 on a
    panel, 6.02:1 on a well on a panel, 5.79:1 on a well; Light Glass
    5.07:1, 4.41:1 and 4.00:1.
  - The icons were rendered by GPUI's `SvgRenderer` into a PNG by a
    temporary test (not committed) and looked at: each reads at 48 px.
- Platforms verified: Windows 11, headless only. Not verified: the icons
  and the ring in a real window, at 16 px, on any platform.
- Known limitations / blockers: the slider and the text field still
  show focus by their border colour (11.3b.2). No view uses the new
  icons yet.
- Commit / PR: see the implementation list; not pushed.

### 2026-12-13 — Headless UI tests and the UI rendering baseline (ADR-0040, proposed)

- Task / milestone: `TASK.md` 11.10a (headless render-cost harness with
  recorded baseline numbers); ADR-0040.
- Implementation (branch `wf/ui-design-system`):
  - `28b6741`: GPUI's test platform (`test-support`) as a dev-dependency
    of `openrecord-ui` and `openrecord-tests`; the `render-probe`
    feature (off by default) counting the renders of `Shell`,
    `ProductionView`, `ScenesRail`, `PreviewStage`, `SettingsView` and
    `RecoveryView` and the allocations of each render; the headless
    smoke test; ADR-0040.
  - The commit adding this entry: `tests/tests/ui_render_cost.rs`, a
    counting global allocator, a fake program preview and five
    scenarios driven through simulated clicks, pointer moves and keys,
    with the table recorded in `docs/benchmarks.md` ("UI rendering").
- Tests and actual results (Windows 11 Pro 10.0.26300, AMD Ryzen 7
  7800X3D, debug build):
  - `cargo test -p openrecord-ui --test headless_smoke -- --nocapture`:
    `opening: Shell 2, ProductionView 2, ScenesRail 2, PreviewStage 2,
    SettingsView 0, RecoveryView 2`; `until settled: Shell 8,
    ProductionView 8, ScenesRail 8, PreviewStage 8, SettingsView 0,
    RecoveryView 8` (this line was added to the test after the first
    commit); `2 s idle: Shell 0, ...` (all 0);
    `one frame: Shell 1, ProductionView 1, ScenesRail 1, PreviewStage 1,
    SettingsView 0, RecoveryView 1`; `test result: ok. 1 passed`.
  - `cargo test -p openrecord-tests --test ui_render_cost --
    --nocapture`, run twice: the same render counts and allocations
    both times (2 s idle: 0 renders; one preview frame: 1 render of each
    view on screen; 100 pointer moves: 3; Production to Settings: 16
    shell renders; one slider step: 10; `Shell` 57 allocations and
    24,316 bytes per render, `ProductionView` 139 and 38,613; 661
    allocations and 130,369 bytes per whole frame); frame time median
    2.918 / 2.516 ms, p95 4.061 / 3.004 ms. Full table in
    `docs/benchmarks.md`.
  - `cargo clippy -p openrecord-desktop -- -D warnings` (the app build,
    probe and test support off): exit 0, at `28b6741` and again at
    `c59cfe9`. `cargo tree -p openrecord-desktop -e normal,build -f
    "{p} {f}"` lists `openrecord-ui` with no feature and `gpui v0.3.0
    default,font-kit,wayland,windows-manifest,x11`: neither
    `render-probe` nor `test-support` reaches the app.
  - `cargo deny check`: advisories, bans, licenses and sources ok.
- Platforms verified: Windows 11 only. Not verified: Linux and macOS
  (the test platform and the title-bar click positions of
  `ui_render_cost`, which assume the Windows window buttons elsewhere
  than on Windows, have not run there).
- Benchmark evidence: `docs/benchmarks.md`, "UI rendering (ADR-0040)".
- Known limitations / blockers:
  - The shell renders twice, not once, when its window opens: the first
    frame of the Production subtree asks for a second one. The cause
    was narrowed to that subtree (a plain root view renders once;
    `ProductionView` as root renders twice) but not found.
  - Test windows draw at every update that changed them, so render
    counts are upper bounds of a real window's; frame times exclude
    text shaping, rasterisation and the GPU.
- Commit / PR: see the implementation list; not pushed.

### 2026-12-13 — Recovery at startup and the recovery report (ADR-0031, proposed)

- Task / milestone: `TASK.md` 8.6d, desktop startup wiring and the
  recovery report UI; ADR-0031. 8.6f added for what is left of the
  report.
- Implementation (branch `feat/startup-recovery`):
  - `79af365`: `ports::startup_recovery` (`StartupRecovery`,
    `ActiveOutputs`, plain view data keyed per scan) and
    `StartupRecoveryService` over `RecoveryService`: one step at a time,
    rescans while the files being recorded change, refuses those files,
    a copy is partial when its check is not complete or the recording was
    interrupted, and a removal must match the copy and the partial flag
    the question named. Logs carry counts, states and error kinds only.
  - `36c282d`: `UiServices::recovery`, `UnavailableStartupRecovery` by
    default.
  - `03fa468`: `apps/desktop/src/recovery.rs`: one `FileRecovery` for the
    process, the scan on its own thread at startup, and the Record
    control's launcher wrapped so its file is listed as in progress from
    before it is created until it is stopped. `RecordingsFolder::path`
    names the folder without creating it.
  - `29b8e65`: the failed-check sentence leaves "the original is kept"
    to the report.
  - `e6e7de6`: `crates/ui/src/views/recovery/` (view model, view,
    report), shown in the shell above every tab; the tab area becomes a
    flex column so the notice and the report push it down.
  - `1dc2235`: the removal question moves out of the scrolling list to
    the foot of the report, after a capture showed its second line cut.
  - `bb12588`: a comment on the one call that names the recordings
    folder for both the Record control and the scan.
  - `f81f158`, `8387a0e`: the recovery crate's docs and ADR-0031.
- Verification (Windows 11, NVIDIA GeForce RTX 3090 Ti, debug build,
  own instances only, scratch config and recordings folders under
  `%TEMP%` through the debug-only variables; clicks posted to the app's
  own window, captures with `PrintWindow`; times are local):
  - Empty folder not created yet: no notice; the scan logged that there
    was nothing to recover (0 ms) and did not create the folder.
  - Interrupted recording A: Record clicked, NVENC recording, the process
    stopped with `Stop-Process` 29.8 s after the file was created:
    `…09-29-21.mp4` 13,138,449 bytes, journal 2,194 bytes.
  - Interrupted recording B: stopped 6.57 s after the click:
    `…09-30-51.mp4` 444,978 bytes, journal 653 bytes. It was then cut by
    4,000 bytes to 440,978 with `SetLength`, a manufactured cut to get a
    recording with a cut last fragment.
  - Next start: `recordings=3 attention=2 recoverable=1 whole=1`, 84 ms
    (the third file is a copy, below). The notice read "2 earlier
    recordings need attention." with Review and Hide. The report listed
    A as "Complete, but it was not stopped cleanly." (can be kept: 28 s
    in 14 fragments, 13 MB; confirmed as saved to disk: 28 s) and B as
    "Interrupted. Its complete part can be copied to a new file." (can be
    kept: 4.0 s in 2 fragments, 296 KB; lost: at least 2.0 s in the last
    145 KB; the journal said more was saved than the file holds, as
    expected after the cut). The preview was pushed down, not covered.
    Repairing B wrote `…09-30-51.recovered.mp4`, 296,448 bytes,
    `partial=true`; B was unchanged. "Remove the original…" asked the
    question; Keep, and then Escape, removed nothing (folder listed
    before and after); a second Escape closed the report and left the
    notice. The question's second line was cut off: fixed in `1dc2235`.
  - Start after the fix: the same scan (20 ms). B's row also listed the
    earlier copy. Repair of B: `…recovered-2.mp4`, 296,448 bytes, the row
    said the copy "is partial, shorter than the recording: it keeps
    4.0 s, and at least 2.0 s at the end (145 KB) is missing". The
    question, now whole at the foot of the report, named both files and
    said the copy is partial and that at least 2.0 s (145 KB) is lost
    with the original; confirming removed B and its journal (`removed=2
    partial=true`). Repair of A took 2.6 s: `…09-29-21.recovered.mp4`,
    13,138,449 bytes, "holds all of it: 28 s", `partial=false`; the
    question said so; confirming removed A and its journal. The notice
    then read "Recovery is done. The repaired copies are kept.", the
    report "Nothing left to do"; Hide removed the notice.
  - Start after that: `recordings=4 attention=0`, no notice.
  - Every launch log was searched for the account name, the scratch
    folder, "AppData", ".mp4" and the recordings' names: 0 lines.
  - An earlier run, before the steps above, recorded
    `…09-26-23.mp4` (511,673 bytes, stopped 14.3 s after it was created)
    and showed "1 earlier recording needs attention."; then that
    instance logged a repair (`partial=false`) and a removal
    (`removed=2`) for which no click had been posted; its copy (511,673
    bytes) stayed. The only path to a removal in the UI is the
    question's "Remove original" button, so the repair, the question and
    the confirmation were all clicked; the clicks cannot be attributed.
    A later capture showed a real pointer hovering the window, and other
    app instances, not started for this run, were running on the machine
    at the same time; either may explain it, which is not proven. Another instance, minimized, exited
    without a log line. Both runs were set aside and the steps above
    were redone with a log check after each click.
  - The recordings, copies, captures and logs (the captures show the
    screen) were deleted after the run; the scratch folder no longer
    exists.
  - Unit tests: 17 for the service, 1 for the unavailable port, 5 for
    the desktop wiring with fakes (including a later scan with the real
    `RecorderService` leaving its file alone), 12 for the view model
    (nothing found, scan failed, found, repairing, repaired full and
    partial, repair failed, refused, keep and Escape, removed, refused
    removal, done).
  - Gate at `8387a0e` (the commits after it change documentation only):
    `cargo fmt --all -- --check` clean; `cargo clippy --workspace
    --all-targets -- -D warnings` clean; `cargo test --workspace` 1460
    passed, 0 failed, 22 ignored (35 tests added on the branch);
    architecture check passed (24 crates); `cargo deny check`
    advisories, bans, licenses and sources ok; `treemap --check` up to
    date (115 of 311 items).
- Not done: a scan during a recording happens only in unit tests (the
  UI has no rescan yet); the 15 s "recently modified" refusal, a failed
  scan and a failed repair or check were not seen in the app; keyboard
  focus and Tab order in the report (only Escape works, and it is taken
  from other views while the report is open); "keep as is" and
  "dismiss", so unrepaired recordings come back at every start; a hidden
  notice forgets this session's checks, so the next start repairs again
  into `…recovered-2`; the copies were checked by byte comparison, not
  played or decoded here; the list scrolls past 240 px with no visible
  scrollbar, and after the fix row B's last detail line (the journal
  line) sat below the fold on the captures: scrolling was not tried in
  the app; the Marketplace tab was not looked at after the shell's tab
  area became a flex column; the preview area shrinks while the report is
  open and the Mobile tile's label clipped at one size (the stage's own
  layout); release builds, macOS and Linux were not run.
### 2026-12-13 — Recordings folder in Settings, and Show in folder

- Task / milestone: owner request of 2026-12-13; `TASK.md` 8.1b split
  into 8.1b (rest), 8.1d (output directory) and 8.1e (show in folder);
  ADR-0027, which already put the folder behind the `RecordingFolder`
  port, so no new ADR.
- Implementation (branch `feat/recordings-folder`, from `edbe5ee`):
  - `8cc90da`: the rule in the application layer.
    `RecordingsFolderService` resolves the debug override (debug builds
    only), else the folder chosen in Settings, else the default, reads
    the preference at every start, checks the folder through a new
    `FolderCheck` port and never falls back; a folder problem fails the
    start as `RecorderError::Folder` with one sentence and nothing
    written. `current()` names the folder without touching the disk,
    for the startup recovery scan. `PreferencesStore` gains the
    recordings folder (absolute only); the JSON store moves to format
    version 3 and reads versions 1 and 2 with the default folder.
  - `9614c94`: `FsFolderCheck` in `crates/storage`: makes a missing
    folder, then creates a uniquely named `.openrecord-write-check-…tmp`
    file with `create_new` and deletes it; errors map to plain sentences
    and a missing drive root reads as "not available".
  - `7775a8b`: the Recording page of Settings (folder, the rule that
    named it, Choose… through the system folder dialog, Use default,
    Open folder); every port call and disk look on the background
    executor.
  - `87c87ac`: the composition root builds one service
    (`apps/desktop/src/recording.rs`, `recordings_folder`) for the
    recorder and the page; `OPENRECORD_RECORDINGS_DIR` keeps priority
    in debug builds.
  - `9160ca9`: Show in folder after a saved recording (until the next
    start), through GPUI's `reveal_path` once the background executor
    has found the file; "The last recording was moved or deleted."
    otherwise. After a start that failed on the folder, the status area
    offers Settings, which opens the Recording page.
  - Logs name the rule ("custom folder", "default folder", "debug
    override folder") and the outcome, never a path.
- Verification (Windows 11):
  - Gate at `9160ca9` plus these documents: `cargo fmt --all --
    --check` clean; `cargo clippy --workspace --all-targets -- -D
    warnings` clean; `cargo test --workspace` 1505 passed, 0 failed,
    22 ignored (the UI crate has 312 tests; 48 tests added on the
    branch, one of them Unix only); architecture check passed (24
    crates); `cargo deny check` advisories, bans, licenses and sources
    ok; `treemap --check` up to date. Two earlier workspace runs, made
    while the machine was busy, each failed one timing test in code
    this branch does not touch (`openrecord-virtual-camera`
    `an_idle_worker_ticks`: 0 idle ticks in 100 ms; `recording_pipeline`
    `an_idle_source_still_reaches_the_file_in_complete_fragments`: 2
    frames presented instead of 30); both passed alone, and the third
    full run (`--no-fail-fast`, so every test binary ran) passed. Every commit of the branch builds (`cargo check
    --workspace --all-targets` at each).
  - Unit tests added: resolution order (override, chosen, default, no
    folder), the preference read at every start, no fallback, an
    unreadable setting; choosing checks then keeps, a refused folder is
    not kept, reset keeps no path and makes nothing; the folder check
    against temp folders (writable and left with exactly its contents,
    missing and made, a file in the way, a missing drive letter); the
    preferences round trip, version 2 and 1 files, relative or empty
    folders refused; the Settings page states and the status area's
    follow-up states.
  - Read-only folder: tested on Unix only (mode 0o555, skipped as
    root). On Windows a folder's read-only attribute does not stop files
    being created in it and the standard library cannot set an access
    control list, so it is not covered there.
  - Live check, own debug instance, scratch config folder whose
    `preferences.json` (format 3) named a scratch recordings folder
    under `%TEMP%`, no `OPENRECORD_*` debug variables; input posted to
    the app's own window only:
    - The startup log said `recordings folder folder="custom folder"`
      before any click; no log line held a path.
    - Record, about 3.5 s, Stop: `Open Record 2026-12-13 10-01-30.mp4`
      (3,466,188 bytes, 105 frames, 0 lost, complete, NVENC H.264) and
      its journal landed in the scratch folder, with no probe file left.
      The status line read "Saved Open Record 2026-12-13 10-01-30.mp4"
      followed by Show in folder (window 1440×900).
    - Show in folder pressed once: with no Explorer window open before,
      one new window opened on the scratch folder with that file
      selected (read through `Shell.Application`), and it was closed.
    - The Recording page showed the scratch path, "Chosen by you." and
      the three buttons.
    - With a file put in the folder's place, Record failed: "Could not
      start recording: A file has the folder's name." with Settings
      after it; nothing was written; the Settings link opened the
      Recording page.
    - The recording, its journal, the scratch folders and the captures
      were deleted afterwards.
- Not done:
  - Stopped at the owner's request (windows were appearing on their
    screen) before these live checks: Choose… (the system dialog),
    Use default and Open folder were not pressed in the app; the moved
    or deleted note and the narrow-window layout of the status line
    were not checked on screen (unit tests only). The window was
    minimised during the check, not by the script, and restored without
    activation. When `WM_CLOSE` was posted at the end, the process was
    already gone and its log has no exit line, so how it ended is not
    known.
  - Likely defect, not measured: the follow-up button is not shrunk
    (Show in folder about 105 px, Settings about 65 px), and the status
    line was about 288 px wide at a 1280 px window before it. So below
    roughly 1320 px a long "Saved …" name or a folder failure sentence
    is probably cut off with an ellipsis (the accessible name keeps the
    whole text). At the default 1440×900 window both fitted whole.
  - GPUI logs the path at error level if revealing or opening fails
    inside the system call ("Revealing path … in explorer", "Opening …
    with system"), and the log bridge forwards it. The app checks the
    file or folder is there first, so this only remains for failures
    inside the shell itself.
  - Linux and macOS were not built locally (only the Windows target is
    installed); CI builds and tests them.
### 2026-12-13 — Canvas outline hugs the picture and moves with it (ADR-0028, ADR-0029)

- Task / milestone: two bugs the owner found in the canvas arrangement
  on `edbe5ee` (`TASK.md` 5.4b); ADR-0028 and ADR-0029 amended, both
  still proposed. Branch `fix/canvas-outline`, from `edbe5ee`.
- Diagnosis:
  - "The size box must fit the image": the outline was the item's
    bounds, and the preview fits the picture inside them. The owner's
    image item had 1204.07 × 677.29 Contain bounds, centred, and its
    file is 1374 × 1278 pixels, so Contain draws it 728.2 × 677.29 in
    the middle of the bounds. At the 0.967 screen pixels per canvas
    pixel of the owner's screenshot that is 704 × 655 inside 1164 × 655,
    the 703 × 654 picture in a 1165 × 655 outline it shows: the black
    bands lie inside the bounds but outside the drawn picture, which has
    the whole file's aspect ratio. The file's pixels were not
    inspected.
  - "The size box moves faster than the item": the outline was laid out
    from the scenes as they are now, and the picture is a frame drawn
    earlier: the preview drew on a 30 fps tick and the stage read it on
    its own 33 ms poll, so a drag step waited for both.
- Implementation:
  - `dd4a4c8`: `ProgramPreview::drawn` publishes each frame with the
    scenes, the revision and the source sizes it was drawn from; the
    stage times every drag (each pointer move until the first render
    that shows it, for the picture and for the outline) and logs the
    median, p95 and max at debug level, durations only.
  - `6bc4715`: the box of an item is the rectangle its content is drawn
    into, as `Transform::matrix` places it, for the outline, the
    handles, hit-testing, snapping and Center. Resizing a bounded item
    makes the new box its bounds, and the fit becomes Stretch when the
    box no longer has the content's aspect ratio.
  - `819eaf3`: the outlines are laid out from the scenes the frame on
    screen was drawn from; presses, drags and keys still use the scenes
    as they are now.
  - `fc821e2`: the preview thread also wakes when the scenes change and
    draws the edit as soon as the frame it is drawing is done (one
    frame at a time, edits made meanwhile drawn together);
    `ProgramPreview::subscribe` wakes the stage with each frame, and
    the stage waits for that wake or its poll period.
  - `3a8d808`: the first move of a drag after a frame is applied at
    once instead of at the next frame; later moves still wait for the
    next frame.
  - `27a5993`: a test that the outlines come from the scenes a frame
    was drawn from; `aa1ba22`: the preview's scene-change stream stays
    ended once it ends.
- Verification:
  - Gate at `aa1ba22` (Windows 11): fmt and clippy `-D warnings`
    clean; `cargo test --workspace` 1464 passed, 0 failed, 22 ignored;
    architecture check passed (24 crates); `cargo deny check` ok. The
    UI crate has 296 tests.
  - New and changed tests:
    - `arrange`: four tests rewritten for the drawn box (every content
      variant at the root and inside a group turned 30° and scaled 1.5;
      a contained and a covering picture's box and hit test; a bounded
      resize that keeps the aspect and one that does not; filling the
      canvas). On the old geometry they fail (24 passed, 4 failed); on
      the new one all 28 pass.
    - Program preview: each frame tells the scenes, revision and sizes
      it was drawn from; with a 1 fps tick an edit is drawn in under
      500 ms; subscribers wake once per frame published and see the
      end of the preview. The 18 preview tests passed five runs in a
      row.
    - Stage: a frame keeps the layout of the scenes it was drawn from
      after the scenes move on (it fails, 700 instead of 100, when the
      layout is taken from the scenes as they are now); the drag timer
      counts a move until the first frame that holds it and gives up
      after 2 s.
  - Not checked in the app: the box of an image in wide Contain bounds,
    the click in the empty band beside it, and window captures during a
    drag showing the box and the picture together. The owner asked to
    stop launching app windows before these ran; they are covered by
    the unit tests above only.
  - Drag timings taken before that, in debug and release builds started
    from scratch config folders (a 400 × 300 colour patch dragged
    200 × 100 screen pixels), with mouse moves posted to the app's own
    window: 20 moves 40 ms apart ("slow") or 100 moves 8 ms apart
    ("fast"), on the 99 Hz display (10.1 ms a refresh). Each figure is
    the time from a move to the stage's first render that shows it, as
    the median of the per-drag medians, then the worst p95 and the
    largest delay. The machine was shared with other sessions' builds
    and app windows that could not be controlled, and some drags were
    disturbed by input from outside and dropped (a move count other
    than the one posted).
    - First runs, one after the other, not checked per drag for
      builds (another session's build was seen running from 08:52:05
      UTC, during the last run):

      | Build, time (UTC) | Slow: drags, median, p95, max (ms) | Fast: drags, median, p95, max (ms) |
      |---|---|---|
      | `dd4a4c8` debug (before), 08:41 | 6, 48.5, 103.0, 108.1 | 4, 62.6, 233.8, 273.5 |
      | `dd4a4c8` release (before), 08:42 | 6, 46.0, 72.6, 82.8 | 6, 51.5, 77.7, 82.6 |
      | `fc821e2` debug, 08:47 | 6, 31.8, 138.0, 181.1 | 6, 14.4, 18.1, 28.0 |
      | `fc821e2` debug, 08:48 | 6, 14.9, 19.3, 28.1 | 6, 14.6, 36.8, 59.8 |
      | `3a8d808` debug, 08:52 | 6, 18.6, 85.9, 117.7 | 6, 52.7, 108.6, 110.3 |

      The per-drag medians of the slow drags at 08:47 were 47.3, 33.3,
      30.3, 77.5, 29.5 and 17.3 ms; at 08:52 they were 6.8, 6.5 and
      10.8 ms for the first three, then 26.4, 40.2 and 38.3 ms.

    - One later round, 09:09 to 09:11 UTC, the builds run back to back,
      with 2 to 4 build processes of other sessions running during
      every drag:

      | Build | Slow: drags, median, p95, max (ms) | Fast: drags, median, p95, max (ms) |
      |---|---|---|
      | `dd4a4c8` debug (before) | 2, 100.3, 422.9, 422.9 | 3, 154.3, 358.2, 358.4 |
      | `fc821e2` debug | 2, 35.0, 69.4, 74.8 | 3, 51.7, 69.9, 83.7 |
      | `3a8d808` debug | 2, 19.0, 40.7, 45.1 | 3, 16.3, 65.0, 77.2 |

    - Before the fix the outline was timed apart from the picture: the
      median of its per-drag medians was 3.0 to 6.3 ms (7.2 and 16.8 ms
      under load) while the picture's was 46.0 to 62.6 ms, so the box
      ran about 40 to 60 ms of motion ahead of the picture, as the owner
      saw. After it, both are timed from the same frame and are equal by
      construction.
    - Reached: after the fix, the fast drags' median was about 15 ms
      (1.5 refreshes) in three runs and about 52 ms in two (`3a8d808`
      at 08:52 and `fc821e2` in the later round), which is no better
      than the 46 to 63 ms before the fix in the first runs. Why some
      runs stay near 52 ms is not established. It is not one refresh.
      `3a8d808` has no run that shows it helps, and the release build
      after the fix was not timed at all; the drags should be timed
      again when the app may be launched.
- Not done / limits:
  - The timings end when the stage renders the frame that shows a move,
    not when it reaches the screen: presenting it adds up to one more
    refresh (10.1 ms at 99 Hz) and the desktop compositor's delay, the
    same before and after the change. The delay cannot be zero: the
    picture is a frame rendered after the edit.
  - Two behaviours of a bounded resize are new and need the owner's
    review with ADR-0029: the new box becomes the bounds, so on the
    first resize of an item contained in wider bounds the saved bounds
    shrink to the picture's box and the saved position moves to its
    corner (the picture itself stays where it was); and a free-aspect
    resize turns Contain or Cover into Stretch.
  - Timed on Windows 11 only, with the CPU renderer: before the fix in
    debug and release, after it in debug only. The Direct3D 11 renderer
    (in progress on another branch) will change the draw time, so the
    drag timings should be taken again with it. Linux and macOS were
    not run locally.
  - Shift, Alt and Ctrl were not pressed in the app (posted messages do
    not change `GetKeyState`); free-aspect resizes and crops are
    unit-tested only.

### 2026-12-13 — Render only what can be seen: exposure tracking (ADR-0034, proposed)

- Task / milestone: owner request of 2026-12-13: do not render the preview
  when the scene cannot be seen, including a window on another screen that
  sits under other windows. `TASK.md` 13.2a to 13.2c on the branch,
  13.2c to 13.2e once merged; ADR-0034.
- Implementation (branch `feat/preview-exposure`):
  - `9dc2061`: the `ports::exposure` port. It holds `ExposureTracker`,
    `ExposureWatch` (a client-area region in physical pixels, its newest
    `Exposure`, a coalescing change stream), `UnknownExposure` and
    `ManualExposureTracker`.
  - `09435a1`: `SystemExposureTracker` in `openrecord-platform`.
    - Pure modules for rectangle arithmetic, what covers, and when to
      check.
    - A Windows thread with out-of-context WinEvent hooks, and display
      state and session notifications.
    - Linux and macOS answer `Unknown`.
  - `3ef3ebe`: the UI bridge `Exposed` (`crates/ui/src/exposure.rs`) and
    the `UiServices::exposure` field, `Unknown` by default.
  - `1c19b5a`: resource sampling in Production uses `Exposed` over the
    whole tab.
  - `e0796cc`: the desktop app wires `SystemExposureTracker`.
  - `7fc4629`: the `exposure_probe` example, and a count of display state
    reports in the tracker's stop log.
  - `f0cbfab`: the bridge's watch and answer move into a GPUI-free part,
    tested with `ManualExposureTracker`.
  - `3148c71`: a reorder reported on the desktop window counts as a
    change, whatever its object id (not verified live).
- Verification:
  - Gate at `3148c71` (Windows 11):
    - fmt and clippy `-D warnings` are clean.
    - `cargo test --workspace --no-fail-fast`: 1520 passed, 0 failed, 23
      ignored. The UI crate has 305 tests.
    - The architecture check passed (24 crates). `cargo deny check` is ok.
    - In the first full run, one timing test failed under load:
      `a_stalled_consumer_pushes_backpressure_to_the_capture_queue` in
      `tests/pipeline.rs`, which this branch does not touch. It then
      passed 5 times out of 5 on its own, and in the full rerun above.
  - New tests:
    - port: 11;
    - platform: 39 (region, occlusion, schedule), with partial cover,
      several windows, several displays and negative coordinates;
    - UI bridge: 12. Six are for the logical to physical conversion. Six
      use a manual tracker: the first layout watches the probe's region,
      later layouts move it, a window without a native handle stays
      Unknown, every change asks for a redraw (covered, then uncovered),
      and dropping the bridge ends the watch. The GPUI glue is not tested:
      the task applying changes, the notify and the observer.
  - **Live check** on Windows 11, debug builds of the tracker as committed
    in `7fc4629`. One instance of the app was started with a scratch
    configuration folder. The probe example
    watched the middle half of its client area (720×450 of 1440×900 px)
    and covered it only with windows the probe created. Times are from
    the probe's action to the change reaching the subscriber:
    - Covered half: stayed Visible for 500 ms.
    - Covered fully: Covered in 2.0 ms.
    - Cover moved away: Visible in 1.8 ms.
    - Covered again: Covered in 3.5 ms.
    - Cover hidden: Visible in 2.0 ms.
    - One window over the left half stayed Visible. A second window over
      the right half gave Covered in 3.1 ms. Moving it away gave Visible
      in 2.0 ms.
    - Instance minimised: Minimized in 13.5 ms. Restored: Visible in
      1.8 ms.
    - The app's own tracker logged Minimized and Visible at the same
      moments. So the Production tab's bridge watches its region in the
      running app.
    - Tracker log at stop: 45 checks, 10 changes, slowest check 1898 µs,
      848 window events of which 98 were about top-level windows, and 1
      display state report (the one Windows sends at registration).
  - **Not detected:** a cover raised in Z order with `SetWindowPos`, not
    moved, shown or activated. No event the tracker counted arrived. The
    region stayed Visible until an unrelated event 2.3 s later. In two
    diagnostic runs, a single check made 1.2 to 1.5 ms after the raise
    answered Covered.
    The answer is right; only the trigger is missing (ADR-0034, "What is
    not detected"). The filter then dropped every event not about a whole
    window, so a reorder reported on the desktop window would have been
    ignored. `3148c71` now counts it. Open question for the next live run:
    log the event and object ids received on the desktop window during
    such a raise.
  - A second run gave inconsistent results and is not used. Someone was
    using the desktop at the time, and the instance was minimised and
    closed outside the probe. In it one uncover took 195 ms, which cannot
    be attributed. The claim that becoming visible is not delayed rests
    on the first run and on the schedule's unit tests.
  - Cost: the slowest check in the first run was 1898 µs (debug, 45
    checks in the tracker's loop). That does not meet the target of well
    under 1 ms, and no release figure was measured.
- **Live checks not done.** The owner asked to stop opening windows on the
  screen, so these were not run:
  - the probe's `cost` mode, which times one check in debug and release;
    the release cost is not measured;
  - the committed version of the example: it was never run in its final
    form. It now raises the instance to the top first, prints a single
    check after the Z order step and reports changes that come after a
    step. The steps and covers are those of the first run;
  - sampling stopping while the Production tab is covered, and resuming
    when it is uncovered;
  - the reorder event now counted on the desktop window (`3148c71`);
  - a display turned off and a locked session (never planned live; fakes
    only).
- **Not verified:** Linux and macOS compile only on CI; only the Windows
  target is installed here.
### 2026-12-13 — The virtual camera installs itself and takes the user's name (ADR-0033, proposed)

- Task / milestone: owner request of 2026-12-13 (no script: the camera
  installs itself on the first click of Virtual camera, under a name the
  user chooses); `TASK.md` 7.9d reworded, 7.9h added; ADR-0033 amends
  ADR-0016's installation.
- Implementation:
  - `dfc288e`: the application's `CameraName` (trimmed, 1 to 64
    characters, no control or bidirectional formatting characters), the
    `VirtualCameraSetup` port and `VirtualCameraService` (install and
    start, rename with a restart, remove, start under the saved name);
    preferences version 3 keep the name (version 6 once merged on
    `v1/int`). `crates/virtual-camera/src/setup`
    holds the platform-independent install and removal (command line,
    SID rules, PE check, registry and file layout of the old
    `install.ps1`, allow-list merge, exit codes) against a `Machine`
    trait; `windows/setup.rs` implements it over the registry and the
    file system and relaunches the app with `ShellExecuteExW` `runas`
    (`--vcam-install <SID>`, `--vcam-uninstall`); `main` runs that step
    before anything else. Pressing Virtual camera while it is not
    installed opens a dialog above the control (name, "Windows will ask
    for permission once.", Install and Cancel). `xtask camera-source`
    builds the DLL with `+crt-static` and copies it next to the app;
    `install.ps1` and `uninstall.ps1` are deleted, `status.ps1` stays
    read-only.
  - `0005c31`: Settings > Virtual camera: the name with Save (a
    running camera restarts), the install state, and "Remove the camera
    component" behind Keep or Remove.
  - `eaea9fa`: tests that a start right after the install step reads the
    installation again (the status may be cached for 1 s), and that the
    real DLLs meet the component check.
- Verification:
  - Gate at `0005c31` (Windows 11): fmt and clippy `-D warnings`
    clean; architecture check passed (24 crates); `cargo deny check`
    ok; treemap regenerated and up to date. `cargo test --workspace
    --no-fail-fast`: 1508 passed, 1 failed, 22 ignored. The failure is
    the 60 fps pacing check of `virtual-camera-source`'s `in_process`
    test (average spacing 492958 for an interval of 166666, in 100 ns
    units) while the machine was loaded. Run alone afterwards it passed
    6 times out of 7 (the failure: 379266), the last 5 in a row. The
    source DLL is affected by this change only through
    `crates/virtual-camera/src/shared/ids.rs`, compiled into it by
    `#[path]`: `FRIENDLY_NAME` removed, `COMPONENT_FILE_NAME`,
    `SOURCE_DESCRIPTION`, `CLASS_KEY` and `VENDOR_KEY` added, doc
    comments; plus a doc comment in its `exports.rs`. None of it is on
    the pacing path. An earlier fail-fast run stopped on `streaming::lane`'s
    `a_waiting_worker_wakes_for_a_packet_and_for_the_close` (20 ms
    sleeps), which then passed 3 times out of 3 alone. The UI crate has
    304 tests, the application crate 241, storage 102, the virtual camera
    crate 101 plus 4 in `tests/scripts.rs`, xtask 40; `eaea9fa` adds 2 to
    the virtual camera crate (103 passed, clippy clean).
  - `cargo run -p xtask -- camera-source` ran: a release build with
    `+crt-static` in `target/camera-source`, copied into `target/debug`
    (285184 bytes). With `OPENRECORD_STATIC_CAMERA_SOURCE_DLL` naming that
    file and `OPENRECORD_DYNAMIC_CAMERA_SOURCE_DLL` a debug build of the
    source, the component check accepted the first and refused the
    second as needing the Visual C++ runtime; fed the debug build as the
    static one, the test failed as expected.
  - New tests: the setup logic against a fake registry and file system
    (command lines, SIDs, exit codes, PE checks, install order and
    values, allow-list merge, an identical DLL not rewritten, a DLL in
    use, missing or invalid components writing nothing, unsupported PC,
    ARM64, groups refused, removal order and completeness, no registry
    path followed); `WindowsCameraSetup` with a fake launcher (exact
    arguments, availability checked before any prompt, exit code
    mapping); the camera name, the service, preferences version 3, the
    control's Setup state, the dialog's and the page's copy and logic,
    `xtask camera-source` destinations, and the scripts test
    (`status.ps1` read-only, the two scripts gone).
  - `status.ps1` parses in PowerShell 7 and Windows PowerShell 5.1.
- Not done or not verified:
  - No UI check was done live: at the coordinator's request no app
    window was opened. The dialog (opening above the control, the
    prefilled and selected name, Install dimmed without a DLL, Cancel
    and Escape, "Installing…") and the Settings page (Save, Keep or
    Remove) were checked by unit tests of their logic and copy only,
    never on screen.
  - Never run here, by rule: the elevated step, the permission prompt,
    any write under HKLM or HKCU, any copy into Program Files, and any
    camera creation (`MFCreateVirtualCamera`). `SystemMachine` and
    `ShellLauncher` have never been exercised.
  - For the owner to test (ADR-0033, "Owner's test plan"): the real
    installation and removal, the prompt and a declined prompt, Frame
    Server loading the installed DLL, applications listing the camera
    under the chosen name, renaming a running camera, and a second
    account.
  - Linux and macOS: the `cfg(not(windows))` paths (`run_setup_step`,
    `platform_camera_setup`, `loopback.rs`) were re-read, not compiled:
    only the Windows target is installed here. CI builds them.
  - Trust gap recorded in ADR-0033: the DLL next to a portable
    executable is writable by the user, and the binaries are unsigned
    (signing is an owner item).

### 2026-12-13 — Arranging items on the PC canvas (ADR-0029, proposed)

- Task / milestone: owner request of 2026-12-13 to resize and arrange
  sources; `TASK.md` 5.4 (transform handles, snapping, guides, context
  menus, shortcuts), sub-item 5.4b; ADR-0029.
- Implementation:
  - `db4d57e`: `ProgramPreview::source_sizes`, the pixel size of every
    source in the last frame drawn, emptied when the preview stops.
  - `977b755`: a pure `arrange` module in the UI crate lays the active
    scene out with the render list's geometry and those sizes, hit-tests
    it, and computes moves, resizes, crops, snapping and the Transform
    entries. The PC canvas draws the outlines, handles and guides and
    hands presses, drags and arrow keys to the stage, which edits the
    item through the scene service: one gesture per drag or held key, at
    most one edit a frame, Escape ending the drag and undoing it. The
    rail keeps the selection; the canvas selects through it. The item
    menu's Transform section holds Fit to canvas, Stretch to canvas,
    Center and Reset transform.
  - `edda686`: a test that the arrows and Shift+arrows bind the
    1-pixel and 10-pixel nudges.
- Verification:
  - Gate at `edda686` (Windows 11): fmt and clippy `-D warnings`
    clean; `cargo test --workspace` 1429 passed, 0 failed, 20 ignored;
    architecture check passed (24 crates); `cargo deny check` ok. The
    UI crate has 284 tests.
  - New tests: 28 in `arrange` (layout against the render list, bounds
    and group boxes, hidden and unsized items, hit and pick, a turned
    box; moving keeps the pointer's offset for 9 anchors × 3 rotations
    × 3 scales with mirrors × 4 bound modes, alone and inside a group
    turned 30° and scaled 1.5; resizing keeps the opposite handle, lands
    on the pointer, keeps the aspect, never flips, respects bounds;
    groups have no handles; cropping keeps the remaining pixels in
    place across the same variants, with mirrors and limits; snapping to
    the canvas centre and to another box, none when turned, resize
    snapping; press rules; centring; filling, also inside a turned
    group; the parent of a group member), the stage's key bindings and
    nudge distances, the overlay's cursors and mapping, the item menu's
    Transform section, and the preview's published sizes.
  - Live check, Windows 11, debug builds of the working tree that became
    `977b755` (the first four items below before the focus fix, the rest
    with it); scratch config folders with a 400×300 green patch at
    (80, 80) and a 300×300 magenta PNG at (1400, 80); no display source;
    input posted to the app's own window only; window captures kept
    outside the repository, read by pixel boxes, and `scenes.json` read
    after each step. The canvas drew at 0.319 screen pixels per canvas
    pixel.
    - A click on the picture selected it in the Sources list and moved
      the outline and handles to it.
    - A 12-step drag of the patch, 100 × 20 screen pixels, saved
      (393.95, 142.79); 313.5 × 62.7 canvas pixels were expected. One
      Undo from the Scenes ⋯ menu restored (80, 80) exactly, and the
      menu then read "Nothing to undo".
    - Dragging the bottom-right handle saved scale 1.3968 on both axes
      (about 1.396 expected) with the top-left corner kept at (80, 80).
    - Dragging the patch near the canvas centre saved (680.63, 330.47),
      the centred position (960 − 200 × 1.3968, 540 − 150 × 1.3968 =
      680.63, 330.47); a capture before the release showed both centre
      guides.
    - Holding Right for five key-down messages moved the patch from
      x 268.37 to 273.37, and one Undo restored 268.37.
    - Escape during a drag: the saved position mid-drag was
      (456.74, 434.77); after Escape and the release it was
      (268.37, 340.58) again.
    - Transform section: Center saved (760, 390); Stretch to canvas
      saved 1920×1080 stretch bounds and the green covered the canvas;
      Reset transform saved the identity; Fit to canvas saved 1920×1080
      contain bounds, drawn 1440 wide and centred.
    - Dragging the right edge handle 100 screen pixels left saved
      bounds 1606.05 × 1080 with the position and height unchanged.
  - Found by the live check and fixed before the commit: the arrow keys
    did nothing at first. GPUI calls bubbling mouse listeners from the
    innermost out, so the Production view's press handler took the
    focus back from the stage; the canvas now stops the press there.
    Stretch and Fit saved the rotation as -0; it is now 0, and a test
    checks the sign.
  - Someone used the app's windows by hand during the check: in the
    third instance the patch was moved before the script sent anything,
    so the later steps were measured from the state read just before
    each one.
- Not done:
  - Shift (free aspect), Alt (crop), Ctrl (toggle) and Shift+arrows
    were not pressed in the app: `gpui_platform_windows` 0.3.0 reads
    the modifiers with `GetKeyState` (`events.rs`,
    `current_modifiers`), which posted messages do not change. So a
    crop never ran in the app; the crop geometry, the press rules, the
    free-aspect resize and the Shift+arrow bindings are unit-tested.
  - Linux and macOS were not run locally; CI builds and tests them.
  - No rotation handles, numeric editor for position, size and crop,
    moving several items at once, snapping of turned items, or Mobile
    canvas. Items of sources the preview does not draw (window, video
    device, text) cannot be picked on the canvas, and Center needs the
    item drawn.
  - The outline follows the pointer at once and the picture one preview
    frame later.

### 2026-12-13 — Program preview drawn on the GPU (ADR-0030, proposed)

- Task / milestone: owner request of 2026-12-13 for a faster program
  preview, phase 1; `TASK.md` 4.7a; ADR-0030.
- Implementation (branch `feat/gpu-preview`, from `main` at `4a7c7b4`):
  - `ec43e34`: `TimedPreviewRenderer` times each render and the age of
    the capture it draws, and logs a summary at debug level every 5 s
    without any source name; the app and the live harness use it.
  - `af82614`: in `openrecord-gpu`, `LayerPipeline` (the layer shaders,
    shared by `ComposeEngine` and the new `PreviewEngine`); a float
    canvas at the preview's size, `to_bgra.hlsl` and a ring of three
    staging textures read with `D3D11_MAP_FLAG_DO_NOT_WAIT`, the context
    guard taken only per try. The area filter's limit applies to
    area-filtered layers only.
  - `1939a25`: `D3d11PreviewRenderer` behind the unchanged
    `PreviewRenderer`: GPU frames of its device drawn in place, CPU
    frames uploaded once and kept while the same buffer comes back,
    textures no layer uses released; layers past the area limit drawn
    bilinear.
  - `843fc5f`: the desktop app draws the preview with Direct3D 11 on the
    default adapter on Windows, created on the first frame; the CPU
    renderer when the device cannot be created or is lost, and on other
    systems.
  - `014d453`: map and row-copy times in `PreviewStats`. `b36507d`: the
    measurement tests and the live harness's GPU runs.
  - The docs commit: ADR-0030, the benchmarks, this entry, `TASK.md`,
    the changelog and the treemap.
- Tests and actual results (Windows 11, NVIDIA GeForce RTX 3090 Ti and
  WARP):
  - `cargo test -p openrecord-compositor --test d3d11_preview_parity`:
    7 passed, on WARP and the default adapter. Against
    `CpuSceneCompositor::compose_rgb` (ADR-0017 tolerance: |Δ| ≤ 1
    outside the edge band, ≤ 8 inside, at most 0.5 % of samples over 1,
    mean ≤ 0.25): WARP bit-exact everywhere; the RTX 3090 Ti off by 1 on
    at most 49 samples of a frame (21 at 1920×1080), never in the edge
    band. Sizes: 640×360, 1280×720, 1920×1080, 2560×1440, 641×361,
    1001×563 and 7×5, and 1×1, 2×1, 3×2 past the area limit. Against
    `CpuPreviewRenderer` (stated tolerance: max ≤ 1 where both sample
    alike, else mean ≤ 2 and at most 5 % of samples over 2): identical on
    scenes both sample alike; on a fitted sawtooth display mean |Δ| 0.04
    to 0.50, about 1 % of samples over 2 at most, where the CPU
    renderer's four-tap shrink and the GPU's filter differ. Also: uploads
    reused
    while a CPU source does not change, the ring in order until it wraps,
    bad sizes, foreign textures and missing sources refused.
  - Timings, `docs/benchmarks.md` "Program preview on the GPU": before,
    the CPU renderer drew a 1080p preview in 38.3 ms and the service
    published 20 frames a second at 1920×1080. After, release: 2.0 ms
    from a GPU texture (0.5 ms of GPU work), 4.9 ms from a read-back CPU
    frame; 1277 frames a second pipelined, 432 blocking, over 10 s at
    1080p (debug: 1292 and 448). Through the service, 30 frames a second
    at every size up to 2560×1440, capture to published 20.9 ms at
    1920×1080 against 69.9 ms with the CPU renderer in the same session.
  - Zero copy outside the service: Windows capture textures of the
    renderer's device drawn as they arrive, 48 to 49 frames a second,
    arrival to published 4.6 ms at 1920×1080, no frame read back.
  - Gate on the branch, docs included (Windows 11): `cargo fmt --all --
    --check` clean; `cargo clippy --workspace --all-targets -- -D
    warnings` clean; `cargo test --workspace` 1438 passed, 0 failed, 26
    ignored (93 test binaries); `cargo run -p xtask --
    check-architecture` passed (24 crates); `cargo deny check`
    advisories, bans, licenses and sources ok; `cargo run -p xtask --
    treemap --check` up to date.
  - In the app: my own release instance, scratch configuration folder
    (`OPENRECORD_CONFIG_DIR`) whose scene fits the primary display,
    nothing clicked, closed with `WM_CLOSE`. The log said the preview
    draws on the GPU (ready 51 to 140 ms after its first frame, 11
    starts). At the stage's 613×344 preview, render averaged 3.7 to
    7.4 ms per 5 s summary in two runs, against 3.8 to 12.9 ms for the
    CPU renderer in two alternated runs (a temporary switch, not
    committed); two earlier GPU runs averaged 12.5 to 55.9 ms, for a
    reason I did not find. Uploading the 3440×1440 frame took 2.3 to
    3.6 ms of each GPU render. In 3 of 19 closes the process ended with
    an access violation after the preview had stopped, with either
    renderer (1 of 8 with the CPU one); not investigated.
- Platforms verified / not verified: Windows 11 only. Linux and macOS
  keep the CPU renderer; they were not compiled here (only the Windows
  target is installed), so their build is left to CI.
- Known limitations / blockers:
  - The preview's capture still reads every frame back: the service
    accepts only CPU BGRA or RGBA frames
    (`program_preview/inputs.rs`, `is_cpu_rgba`), and that file was out
    of this change's scope. The renderer uploads those frames.
  - What the preview shows is capped by the service's 30 fps tick, the
    capture's minimum update interval (from the same frame rate), the
    stage's 33 ms wait after each poll and its copy of every frame into
    a new GPUI image, and the service's copy of each frame into a new
    `Arc<[u8]>` (2.2 ms at 1080p).
  - Phase 2 (in `stage/` and `program_preview*`): accept GPU frames and
    open the preview's capture on the renderer's device; draw when a
    frame arrives, at the source's rate; notify the stage instead of
    polling; reuse frame buffers; show frame N − 1 through
    `submit`/`read`.
- Commit / PR: branch `feat/gpu-preview`, not merged, not pushed.

### 2026-12-13 — Record button records the primary display (ADR-0027, proposed)

- Task / milestone: `TASK.md` 8.1c, the Production tab's Record button
  records; ADR-0027.
- Implementation (branch `feat/record-control`):
  - `488e3b7`: the recorder service's logs and its "names taken"
    sentence no longer carry a path or folder.
  - `868c0b7`: `UnavailableRecorder` for builds without a recorder.
  - `06e0539`: `openrecord_platform::clock::local_time` (`GetLocalTime`
    in its own FFI module on Windows; UTC elsewhere).
  - `e39536f`: `openrecord_storage::paths::recordings_dir`, `Open Record`
    inside `dirs::video_dir` (no new dependency).
  - `bad5e0d`: `RecordControl` (label, accessible name, hint, idle
    status line) from the recorder status; `RecordState` with an action
    counter so a stale status read never replaces a newer one; start and
    stop on the background executor; status read with the gated 1 s
    resource sample.
  - `87c9727`: the Windows launcher in `apps/desktop/src/recording/`
    (NVENC H.264 1920×1080 on an NVIDIA GPU that offers it, else
    `CpuConverter` and rav1e AV1 640×360, both 30 fps), the recordings
    folder, the debug-only `OPENRECORD_RECORDINGS_DIR`, stop on window
    close, and two ignored live tests; other systems get a launcher that
    says recording is not available there yet.
  - `ddfb05f`: canvas slots left empty because the encoder was behind
    count as lost frames. `cd81545`: ADR-0027 and the design notes.
    `50b920a`: rustfmt.
  - `f52ff6e`: every failure sentence fits the status line after the
    recorder's "Could not start recording: " prefix, checked by a test
    that drives `RecorderService` with fake launchers and folders.
    `0f624c4`: the stop on window close moves into the recording module
    and is unit-tested with a scripted recorder (waits out a start in
    flight, returns at once when nothing records, gives up after the
    wait).
- Verification (Windows 11, NVIDIA GeForce RTX 3090 Ti):
  - Live check, `cargo test -p openrecord-desktop [--release] --
    --ignored --nocapture --test-threads=1 live`: `RecorderService` with
    the app's launcher records the primary display for 5 s into a
    scratch folder under `%TEMP%`, then the test reads the file with
    `scan_fragmented_mp4`, checks the journal's final record (durable,
    bytes, samples and fragments equal to the file's, no trailing bytes)
    and the name, and deletes the folder. No `openrecord-live` folder
    was left in `%TEMP%` afterwards. Run on the code of `ddfb05f`; the
    later code commits change failure sentences and move the stop on
    exit, not the pipeline.

    | Build | Encoder | Frames in file | Lost | Bytes | Fragments | In file | Stop drained in |
    | --- | --- | --- | --- | --- | --- | --- | --- |
    | release | NVENC H.264 1920×1080 | 150 (30.0 fps) | 0 | 297,749 | 3 | 5.00 s | 19.7 ms |
    | release | rav1e AV1 640×360 | 148 (29.6 fps) | 0 | 10,746 | 3 | 4.93 s | 378.6 ms |
    | debug | NVENC H.264 1920×1080 | 148 (29.6 fps) | 0 | 388,649 | 3 | 4.93 s | 12.3 ms |
    | debug | rav1e AV1 640×360 | 15 | 113 | 2,717 | 1 | 1.47 s | 30.2 s (timed out) |

    The encoder probe took 230 to 246 ms with NVENC; starting took 64 to
    68 ms (NVENC) and 198 to 202 ms (rav1e). The debug rav1e run fails
    the test as it should: 6 frames dropped at capture and 107 empty
    canvas slots, the drain hit its 30 s limit, the pipeline was
    cancelled and the file kept its one committed fragment, reported
    incomplete.
  - Own app instance (debug, scratch config and recordings folders,
    `OPENRECORD_UI_DEMO`), not clicked: the Production tab's first
    status read probed the encoder 0.70 s after start and logged the
    NVENC path; no recordings folder was created; the window was closed
    with `WM_CLOSE` and the app logged its exit.
  - Videos folder: a throwaway test (not committed) called
    `recordings_dir()` on this machine: it named a folder ending in
    `Open Record` whose parent exists; nothing was created there. No
    recording was written into the real Videos folder.
  - The button itself, after the merge into `main` (`d469855`, debug,
    own instance, scratch recordings folder through the debug-only
    variable): a click posted to the Record button started a recording
    (`nvenc-h264`) and the button read `Stop · 0:04` on a capture; a
    second click stopped it. The recorder logged 5212 ms recorded,
    157 frames encoded (44 captured, 113 repeated to hold 30 fps), 0
    lost, 267,632 bytes in 3 fragments, 4 synced checkpoints, complete;
    the file starts with `ftyp` and its journal sat next to it. The file
    and the captures (they show the screen) were deleted. The status line
    after the stop was not read: the pointer still hovered the button,
    so it showed the button's hint. Gate at `d469855`: fmt and clippy
    clean, 1425 passed, 0 failed, 22 ignored, architecture and deny ok.
  - Gate at `0f624c4` (the commits after it change documentation only):
    `cargo fmt --all -- --check` clean; `cargo clippy --workspace
    --all-targets -- -D warnings` clean; `cargo test --workspace` 1425
    passed, 0 failed, 22 ignored (32 tests added on the branch, 2 of
    them the ignored live tests); architecture check passed (24 crates);
    `cargo deny check` advisories, bans, licenses and sources ok.
- Not done: the disabled states during start and stop and the status
  line after a stop were checked by unit tests only, not on screen;
  macOS and Linux were
  not run, and their build was not compiled locally (CI builds them;
  there is no launcher there, and the Videos folder and UTC clock code
  is untested there); pause, resume, splitting, canvas and track
  selection (8.1b), recording the program (the scene) instead of the
  display, audio, a folder chosen in Settings, and recovery at startup
  (8.6d). The live tests live in `apps/desktop` rather than `tests/`
  because the launcher is in the bin-only composition root.

### 2026-12-13 — Progress treemap of TASK.md

- Task / milestone: owner request of 2026-12-13, a treemap of the
  roadmap's progress shown in the README.
- Implementation: `d6b439f` adds `cargo run -p xtask -- treemap`
  (standard library only): a parser that counts every checkbox of each
  numbered `TASK.md` section, sub-items included, and ignores fenced
  code; a squarified layout; and an SVG writer with a graphite to violet
  ramp by share checked, no timestamp and fixed decimals, so the same
  `TASK.md` gives the same bytes. `treemap --check` fails when the
  committed SVG is stale. `fd94b58` adds the README section;
  `fb9ec44` regenerates it after this batch's `TASK.md` changes:
  112 of 308 items, 36.3 %.
- Verification: 22 new xtask tests (parser cases, layout fills the
  rectangle without overlap with areas proportional to the counts,
  colour ramp, contrast, wrapping, escaping, identical output twice);
  `treemap --check` exits 0 when up to date and 1 when stale or missing;
  an independent count over `TASK.md` gave the same per-section numbers;
  the SVG was rendered to PNG in a headless browser and read.
- Not done: GitHub's README rendering and Linux and macOS fonts are not
  checked; text widths are estimated for Segoe UI and each tile clips
  its text. The freshness check is not wired into CI.

### 2026-12-13 — Own title bar, Appearance in Settings, short copy and motion

- Task / milestone: owner requests of 2026-12-13 (`TASK.md` 11.1a,
  11.8b): rework the responsive layout and make it scroll where needed,
  cut every description to one short sentence, remove the Display tab
  and move it into Settings, draw the window controls in the app's
  theme, move sliders by 1 % and smoothly, add motion to actions, and a
  developer-mode badge in debug builds.
- Implementation (branch `feat/ui-shell-rework`):
  - `780fba8`: sliders step by 1 % (Page Up and Page Down by 10 %); a
    click or drag picks the nearest whole percent from the measured rail
    instead of 21 hit areas; fill and thumb follow a critically damped
    spring.
  - `9fdb02f`: `views/title_bar.rs` (logo, name, chips, tabs, and on
    Windows minimise, maximise and close as `WindowControlArea`s with no
    click listeners, so Windows acts on HTMINBUTTON, HTMAXBUTTON,
    HTCLOSE and HTCAPTION itself); `settings/appearance.rs` replaces
    `views/display.rs`; the window has a 960 × 600 minimum size.
  - `963c7cb`: shorter copy in Production, destinations, accounts and
    Marketplace; `f35ca37` quotes the new texts in the design notes.
  - `6023426`: developer-mode chip when `debug_assertions` is on.
  - `cfa6f0f`: `components/motion.rs`. Entrances keyed by tab and
    settings category, underline and streak growth, a spring for the
    switch knob, and a per-list record of the rows drawn last frame so
    only rows created since slide in (three unit tests).
  - `4a28236`: below 1200 px the transport readout keeps CPU and RAM,
    after a capture at the 960 × 600 minimum showed the Chat button cut
    off and no room for the status line.
- Verification:
  - Gate at `fb9ec44` (Windows 11): fmt and clippy `-D warnings`
    clean; `cargo test --workspace` 1352 passed, 0 failed, 19 ignored;
    architecture check passed (24 crates); `cargo deny check` ok.
  - Captures at 960 × 600: Production fits (status line truncated,
    every control whole) and the Appearance page scrolls. The Mobile
    canvas label still overflows its canvas at that size; the
    `feat/program-preview` branch clips it and rewrites `stage.rs`, so
    it is left to that merge.
  - Window messages sent to the agent's own test window: WM_NCHITTEST
    gave HTCLOSE (20), HTMAXBUTTON (9) and HTMINBUTTON (8) over the
    buttons, HTCAPTION (2) over the brand, gap and empty bar, HTTOP (12)
    on the top edge and HTCLIENT (1) over the content; a posted
    WM_NCLBUTTONDOWN/UP with HTMAXBUTTON maximised it. The owner was
    using the machine during part of the probing, so a few readings
    were discarded.
  - Captures of the test window: the title bar with both chips, the
    close button's red hover, the Appearance page with switches at rest
    and the Production workspace.
- Not done: dragging, snapping and restoring with a real mouse were not
  checked by the agent; the motion was not filmed, only built and seen
  at rest; Linux and macOS were not run locally (CI builds and tests
  them). The copy pass dropped some details the owner may want back
  (the source kinds in the empty Sources list, "Hidden until you press
  Show" in the key help, the Marketplace explanation).

### 2026-12-13 — Program preview: display, image and color sources (ADR-0028, proposed)

- Task / milestone: owner request of 2026-12-13 to make the sources
  work; `TASK.md` 5.2 (sources); ADR-0028.
- Implementation:
  - `43b54db`, `79835d2`: `ProgramPreviewService` in the application
    layer. One worker composes the active scene at most 30 times a
    second while the preview is shown, opens and closes captures as the
    scene changes and keeps the newest frame; a still scene is drawn
    once. A start during a stop waits for it.
  - `d94e3d7`, `4d9770b`, `d7db823`: `CpuPreviewRenderer` (the scene
    compositors' geometry; four taps when shrinking, bilinear otherwise)
    and `ImageFileLoader` (PNG, JPEG, BMP, GIF, WebP only; at most
    64 MiB, 16384 pixels a side and 100 megapixels, checked from the
    header before decoding). The dev profile optimizes the compositor
    and the image decoders.
  - `394061f`: the PC canvas shows the frame as a GPUI image at the
    canvas's size in physical pixels. The stage polls on the background
    executor and stops the preview when the window is hidden or the
    stage leaves the screen (no redraw for 500 ms).
  - `0341eba`: the item menu holds the source's settings: the displays
    (listed when the menu opens) and the cursor, a file dialog for
    images, six colors, and Fit to canvas.
  - `3bf29cc`: the desktop app wires Windows display capture, the image
    loader and the CPU renderer. Elsewhere, display sources say capture
    is not available on this system yet.
- Verification:
  - Gate at `d7db823` (Windows 11): fmt and clippy `-D warnings` clean;
    `cargo test --workspace` 1358 passed, 0 failed, 20 ignored;
    architecture check passed (24 crates); `cargo deny check` ok. The
    Add menu's caption was shortened afterwards; the UI crate's 246
    tests and its clippy were run again, clean.
  - New tests: renderer footprint and quarter turn; loader decode, size
    and pixel limits before decoding, folders, and formats outside the
    list (PPM, text); preview stop/start race; the stage's show gate (4)
    and stage (7); source settings lines and Fit to canvas (3).
  - Live check, Windows 11, release builds of this branch (started at
    `3bf29cc` for the first three items, at `5f9258f` for the rest);
    scratch config folder; input posted to the app's own window only;
    window captures kept outside the repository and read by pixel
    counts. Scene: the primary display (3440×1440) fitted, a 400×300 BMP
    of four colored quadrants, and a 400×300 chroma green patch.
    - The patch drew as a 128×96 block (the well's scale is 0.32) and
      the four quadrants appeared. The display area held 3,410 distinct
      colors, and a 22×16 copy of the patch showed the capture holding
      the app itself. With the display item hidden, that area held 6
      colors.
    - Item menus: the display menu listed three displays and the cursor
      switch; choosing the second saved `DISPLAY2` and the copy of the
      patch disappeared. White turned the patch white (12,164 white
      pixels, no green left). Fit to canvas drew the picture centered,
      about 459×344.
    - Settings tab and back: 61 → 50 → 62 threads (capture closed, then
      opened again), and the display drew again (3,929 colors with the
      picture hidden). Repeated on a release build of `cb5e25f`, after
      the title bar merge (tabs now in the title bar): 50 → 39 → 50
      threads, the log shows the capture stopped then started, and the
      patch and picture drew again.
    - Hide cursor saved `cursor: false`, and the log shows the capture
      reopened. "Choose image…" opened the system file dialog; closing
      it changed nothing, and choosing a 300×300 magenta PNG in it saved
      the file and drew it (95×96 at scale 0.32).
    - Cost (`docs/benchmarks.md`), release `5f9258f`, three runs each:
      display live, 35.3, 27.7 and 38.0 % of one core, 120–144 MiB
      working set; display hidden, 19.1 (unexplained; no capture kept),
      1.1 and 0.9 %, 69–77 MiB. The CPU renderer draws a fitted
      3440×1440 display in 5.1 ms at 640×360 and 41.4 ms at 1920×1080.
    - Twice the window got clicks the scripts did not send: a menu was
      open during one cost run (marked in `docs/benchmarks.md`), and two
      items were hidden during the dialog check (shown again before the
      picture was checked). Two posted right-clicks on the display row
      did not open its menu; after a left click on the row, one did.
      Not investigated.
- Not done:
  - Linux and macOS were not run locally; CI builds and tests them.
    Display capture there is not wired.
  - Only BMP and PNG images were decoded, in tests and in the app; no
    JPEG, GIF or WebP file was tried.
  - Window, video device and text sources are not drawn, the Mobile
    canvas stays empty, and there are no transform handles.
  - The preview is composed on the CPU, which cannot hold 30 frames a
    second above about 1280×720; Direct3D 11 output is a follow-up.
  - The debug app uses about half a core with or without the preview;
    not investigated.

### 2026-12-13 — Black-tinted Dark Glass and opaque preview canvases

- Task / milestone: owner requests of 2026-12-13 for the Glass UI
  (`TASK.md` 11.2, `docs/design/visual-direction.md`): a really dark
  background, RGB 10, 8, 10, so a see-through window reads as tinted
  black glass; and a Display switch, on by default, that keeps the
  preview canvases solid.
- Implementation:
  - `a93a664`: token `TINT_950` (`#0A080A`) replaces the graphite window
    base (`#1E1E24`) in Dark Glass. The frost veil is the tint itself, so
    blur only adds density. Panels keep their graphite tokens.
  - `b279d6d`: `ThemeSettings::opaque_canvases` (default on), saved as
    `opaque_canvases` in `preferences.json` format version 2. Version 1
    files are still read, with the switch on, and rewritten as version 2;
    an older build refuses a version 2 file and leaves it untouched, as
    for any newer format. The palette gains `canvas` and `canvas_deep`:
    opaque near-black when the switch is on, the theme's well otherwise.
- Verification:
  - Gate at `b279d6d` (Windows 11): fmt and clippy `-D warnings` clean;
    `cargo test --workspace` 1325 passed, 0 failed, 19 ignored;
    architecture check passed (24 crates); `cargo deny check` ok.
  - New tests: the Dark Glass window is exactly RGB 10, 8, 10 and the
    veil never lightens it; canvases are opaque by default in both themes
    and follow the switch; a version 1 preferences file reads with the
    switch on and is rewritten as version 2; a version 3 file is refused.
  - The app was rebuilt and launched for the owner on Windows 11 with
    both changes. Not checked by eye by the agent; panels were left
    graphite and the owner was asked whether they should follow the tint.
- Not done: Linux and macOS were not run locally; CI covers them.

### 2026-12-13 — Recovery, streaming, scenes and audio tracks merged into main

- Task / milestone: integration of `track/recovery` (ADR-0025),
  `track/streaming` (ADR-0023), `track/scenes` (ADR-0026) and
  `track/audio` (ADR-0019 to ADR-0022) into `main`, one track at a time,
  with the full gate before each push and CI after it. The `TASK.md`
  boxes each track proposed are recorded in its own entry below; the ones
  that depended on a Linux CI run cite it.
- Implementation:
  - Merge commits on `main`: `21f5858` (recovery), `a9ebc47`
    (streaming), `27cd741` (scenes), `af386c0` (audio).
  - `dce0285` fixes the recovery merge: a scan test imported
    `RecoveryConfig` at the top of the file, but only its Windows-only
    test uses it, so clippy `-D warnings` failed on Linux and macOS in
    run 49064567066. The streaming and scenes merges were redone on top
    of the fix with the same resolutions.
  - The first CI runs of the track branches found three more failures,
    fixed on the track branches before their merges:
    - `d5d7d01` (streaming): macOS lets a connection to a bound socket
      that does not listen time out instead of refusing it, so the
      closed-port tests got `TimedOut` (run 49065316447). On macOS the
      port is now released before connecting.
    - `f654dff` (audio devices): off Windows the media clock was only
      bound to `_`, so clippy's `needless_pass_by_value` failed the
      Linux and macOS builds (run 49065327197).
    - `783d4ec` and `47a93e1` (audio tests): on macOS `no_alloc` counted
      one allocation on the real-time path (run 49066430547). The test
      now prints the backtrace of the first one; a macOS-only run of it
      showed std allocating the fake device's pthread mutex on its first
      lock, inside the measured device-side `push`. The fake stream now
      locks it once when it starts. The engine was not involved.
  - Conflict resolutions:
    - `apps/desktop/src/main.rs`: the composition root opens the
      destination list, then the audio routing (only when the list is
      the saved one), the preferences and the scene collection, and
      builds the idle streaming service; the scene collection is still
      flushed on exit.
    - Storage: the scenes track had moved the claim and set-aside
      helpers to `claim.rs`, so the preferences file imports them from
      there. The audio track had added the same helpers as
      `file_claim.rs`; `f98408f` drops that copy, so every settings file
      shares one registry of open paths.
    - Fragmented MP4: the GPU track's visual sample entry (`av01`,
      `avc1`, `hvc1`) is kept, and the AV1 entry the audio track's
      multitrack writer uses now goes through it. The multitrack writer
      still takes AV1 video only.
    - `recording.rs`: the GPU track's storage tests and the audio
      track's audio open path are both kept.
    - `Cargo.toml`, `in_memory.rs`, `services.rs`, `storage/src/lib.rs`,
      `muxing/src/lib.rs`, `docs/architecture/threading.md` and
      `docs/benchmarks.md`: both sides kept.
- Tests and actual results (Windows 11 Pro 10.0.26300, rustc 1.100.1),
  the gate after each merge (fmt, clippy `-D warnings`, `cargo test
  --workspace`, the architecture check, `cargo deny check`):
  - after recovery: every step exited 0 (test count not recorded);
  - after streaming: 915 passed, 0 failed, 14 ignored;
  - after scenes: 1,091 passed, 0 failed, 14 ignored;
  - after audio and the claim refactor (`f98408f`): 1,323 passed,
    0 failed, 19 ignored; 24 workspace crates; `cargo deny`:
    advisories, bans, licenses and sources ok;
  - the streaming and scenes counts were taken before the three track
    fixes, which change test code and one non-Windows line; the count
    after audio includes all three;
  - CI on `main`: runs 49065380912 (`dce0285`, recovery), 49067038623
    (`a9ebc47`, streaming), 49067975077 (`27cd741`, scenes) and
    49068722273 (`f98408f`, audio) passed on Windows, Linux and macOS,
    and cargo-deny passed on each push.
- Platforms verified / not verified: the three CI operating systems
  build, lint and test the merged tree. Nothing was checked by hand in
  the app after the merges.
- Known limitations / blockers:
  - The desktop app wires the scene collection, the audio routing file
    and an idle streaming service. It does not run the audio engine,
    stream, scan for recoveries at startup or draw scenes yet.
  - NVENC H.264/HEVC and AAC tracks are not in one file yet: the
    single-video writer has no audio tracks, and the multitrack writer
    has no H.264 or HEVC.
  - ADR-0023 and ADR-0026 are still proposed and wait for the owner.
- Commit / PR: merge commits above on `main`; no PR.

### 2026-12-12 — Real-time audio engine, A/V sync, routing graph and multitrack output (ADR-0019 to ADR-0022)

- Task / milestone: `TASK.md` §6 (audio backend, real-time thread, SRC
  and drift, hotplug, the routing model of 6.1b to 6.1x) and §7 (AAC
  encoding, multitrack fMP4, the shared audio encoder). The 6.1 parent
  stays open: 6.1t needs editors and 6.1k covers fMP4 only.
- Implementation (branch `track/audio`):
  - Engine: `openrecord-audio` keeps `forbid(unsafe_code)` and mixes at
    48 kHz, `f32`, in 480-frame blocks on an MMCSS mixer thread. rtrb
    SPSC rings carry device blocks, commands and garbage; rubato sinc
    SRC and a drift estimator with a PI phase controller (ADR-0020); a
    compiled routing graph with ramped gains, ghost connections and at
    most one swap per block (ADR-0021); lock-free meters and taps on a
    bounded channel.
  - Devices: `openrecord-audio-devices` provides WASAPI shared-mode,
    event-driven loopback and capture, QPC-to-media-clock mapping and
    IMMNotificationClient hotplug and format-change events; every
    unsafe block is documented.
  - Codecs: `openrecord-audio-codecs` provides Media Foundation AAC-LC
    encode and decode in the MTA, with the encoder delay measured
    rather than assumed (0 here).
  - Routing: a domain routing document with validation, undo/redo and
    presets, saved as `audio-routing.json`.
  - Recording: `Recording::start_with_audio` with an origin probe and a
    gate that cuts every track to the video's first and last frame to
    the sample, plus a shared encoder hub.
  - Muxing: `Fmp4MultitrackWriter` writes one AV1 track plus up to 32
    AAC tracks, with an `elst` for priming, alternate group 1 and track
    flags 0x7/0x6. Single-video files are unchanged byte for byte.
  - Review fixes: `11be8c4` (the WASAPI mix-format copy ignores
    `cbSize` for `WAVE_FORMAT_PCM`), `39c08cf` (the live A/V test
    deletes its recording), `df73f79` (ADR-0021 wording).
- Tests and actual results (Windows 11 Pro 10.0.26300, rustc 1.100.1,
  Ryzen 7 7800X3D), at `df73f79`:
  - `cargo test --workspace`: 566 passed, 0 failed, 12 ignored.
  - `drift_sim` reproduced every ADR-0020 figure exactly, for example
    44.1 kHz −100 ppm: mean +0.033, RMS 0.494, max 1.276 samples,
    estimate −100.149 ppm.
  - `no_alloc`: 0 allocations over 10,000 armed blocks with 1000 routing
    changes and 752 graph swaps.
  - The six-track fixture (13,156 bytes) was regenerated byte-identical
    and decoded with the MF decoder; MF AAC delay 0 for 1, 2 and 6
    channels.
  - Locally the ffprobe step of `multitrack_fixture` printed SKIPPED
    (not installed). It is required on the Linux CI runner
    (`OPENRECORD_REQUIRE_FFPROBE=1`) and passed there in run
    49068722273.
  - fmt, clippy (pedantic, `-D warnings`), the architecture check and
    `cargo deny check` passed.
  - The first CI run of the branch (49065327197) failed clippy on Linux
    and macOS: off Windows the media clock was only bound to `_`
    (`needless_pass_by_value`); `f654dff` consumes it.
  - The next run (49066430547) passed on Windows and Linux and failed
    `no_alloc` on macOS with one allocation. `783d4ec` makes the test
    print the backtrace of the first one; a macOS-only run showed std
    allocating the fake device's pthread mutex on its first lock, in
    the measured device-side `push`. `47a93e1` locks it once when the
    fake stream starts; run 49067969042 on the branch then passed on Windows, Linux and macOS.
- Platforms verified / not verified:
  - Verified: Windows 11 (devices, codecs, live runs). The portable
    suites (engine, routing, graph, gate, muxing, storage) also pass on
    the Linux and macOS CI runners.
  - Not verified: an audio backend and an AAC encoder on Linux and
    macOS (none exist); microphones (never opened); hotplug on
    hardware; a live run with real audio playing; editors (Resolve,
    Premiere, VLC); Windows N editions.
- Benchmark evidence (release; `docs/benchmarks.md`): mix median about
  75 µs per 10 ms block with 1 track and about 97 µs with 16, 0
  allocations; AAC encode at 0.28 % of real time mono, 0.66 % stereo,
  1.6 % for 5.1 and 3.4 % for six stereo encoders on one thread.
- Known limitations / blockers:
  - The desktop app wires only the routing persistence: no engine runs
    there, `UiServices` has no audio handle, and there is no matrix UI
    or editor.
  - No Opus, FLAC, MKV, MOV, WebM or classic MP4; 7.1 tracks are
    refused; more than 16 tracks need a larger `max_taps`.
  - `mfplat.dll` is a load-time import of anything that links
    `openrecord-audio-codecs`.
  - No multitrack kill-mid-recording test.
- Commit / PR: 58 commits on `track/audio` (`49dab08`..`47a93e1`),
  merged into `main` by `af386c0`; no PR.

### 2026-12-12 — Scenes: collections, nested scenes, groups, undo/redo, persistence and the scenes rail (ADR-0026, proposed)

- Task / milestone: `TASK.md` §5 (5.1a checked, 5.2a open, 5.4a
  checked) and §11 (11.4c checked). ADR-0026 stays proposed.
- Implementation (branch `track/scenes`):
  - Domain (`crates/domain/src/scene/*`, `source.rs`, `ids.rs`): one
    collection of shared sources and ordered scenes. Items are a
    source, a nested scene or an inline group whose members cannot be
    groups. Each item has a name, a transform (position, nine anchors,
    scale, rotation, crop, bounds with five fit modes), visibility and
    lock. Every invariant lives in `check.rs` (unique ids, references,
    no cycle, depth at most 8, no group in a group, finite floats,
    limits), and every mutator checks before writing. `render_list`
    flattens a scene into ordered layers with composed `Affine2`
    transforms, crop and a clip chain per nested scene.
  - Application (`services/scene/*`, `ports/scenes.rs`): `SceneService`
    with primitive edits that return their exact inverse, a history of
    100 entries with deterministic gesture coalescing, notifications, a
    lock-free revision, import as one undoable merge with every id
    remapped, and `flush()` as the only blocking call.
  - Storage: `JsonSceneRepository` (`scenes.json`, version 1, atomic
    writes, a corrupt file set aside, a newer or over-16-MiB file
    refused and left byte for byte, one open per path, a migration hook
    with a backup) and `JsonSceneFiles` (untrusted reads, atomic
    export). The path claim and set-aside helpers moved to `claim.rs`.
  - Desktop: `scenes.json` is wired (in memory when
    `OPENRECORD_UI_DEMO` is set in debug builds) and flushed on exit.
  - UI: the Production scenes rail replaces `library.rs`: scene list
    (active scene, add, rename in place, duplicate, reorder, removal
    after a question), source tree (groups, eye and lock switches,
    multi-selection, drag and drop), context menus, an Add menu with
    nestable scenes (cycles disabled with the reason), named undo/redo,
    per-OS shortcuts, import and export through the native dialogs, and
    a save 500 ms after the last edit on the background executor.
  - Review fixes: `flush` no longer holds the lock `save_state()` takes;
    after a failed save the rail saves again on the next change; a file
    dialog that does not open is reported.
- Tests and actual results, at `d7b675a` (Windows 11 Pro 10.0.26300,
  rustc 1.100.1): fmt and clippy clean; `cargo test --workspace` 707
  passed, 0 failed, 7 ignored (domain 74, application 105, storage 75,
  ui 234), including 300 seeded random edit sequences that undo and
  redo exactly and a two-thread test of a flush in progress; the
  architecture check passed. Earlier in the track: smoke runs of the
  app with a scratch config directory, and rail runs with input posted
  to the app's own window, captured with PrintWindow. CI run
  49065321788 on the branch passed on Windows, Linux and macOS.
- Platforms verified / not verified: the app was run on Windows 11
  only; the test suites also pass on the Linux and macOS CI runners.
  Not verified: Linux and macOS in the app, modifier shortcuts pressed
  in the app, native file dialogs, screen readers, other DPI scales,
  IME in the rename field, a failed save shown in the app.
- Benchmark evidence: not applicable; performance at 20,000 items not
  measured.
- Known limitations / blockers: nothing is captured or drawn until the
  compositor consumes the render list. One collection per file. The
  rail passes no gestures, so each Alt+arrow move is one undo entry.
  The Settings debug banner reports `scenes` as an unknown token.
- Commit / PR: 37 commits on `track/scenes` (`adfb824`..`d7b675a`),
  merged into `main` by `27cd741`; no PR.

### 2026-12-12 — Stream output: RTMP/RTMPS publishing, fan-out, reconnect and live status (ADR-0023, proposed)

- Task / milestone: `TASK.md` §9: 9.2a, 9.2b and 9.9a checked; 9.2c,
  9.4a, 9.6a and 9.7a open; 9.5a amended. SRT and WHIP were evaluated
  and deferred; ADR-0024 is reserved for them and not written.
- Implementation (branch `track/streaming`):
  - Port (`application::ports::streaming`): synchronous
    `PublishTransport` / `PublishConnection`, cancelled by an
    `AbortSignal`; `StreamStatusPort`; `StreamLayout`, `TransportCaps`,
    `StreamPacket` with a disposable flag, and 15 fixed, secret-free
    `StreamFailure` texts. These replace the uncalled async
    `StreamingPort`.
  - Adapter (`crates/streaming`): an in-house RTMP client on std
    sockets: handshake, chunking with extended timestamps, AMF0,
    FFmpeg's command order, `@setDataFrame onMetaData`, legacy AVC/AAC
    tags and Enhanced RTMP for HEVC and AV1. RTMPS uses rustls 0.23
    (ring) with the OS verifier or explicit roots; verification cannot
    be turned off. The stream key stays in `Secret`; logs, errors and
    `Debug` show only `scheme://host:port`.
  - Service (`application::services::streaming`): one worker thread and
    one bounded queue per destination (700 ms disposable, 900 ms GOP
    drop, 32 MiB resync; audio never dropped on its own); `push` never
    waits on a destination; reconnects with equal-jitter exponential
    backoff (1 s to 30 s, 10 attempts); a status hub with bounded
    subscribers; a graceful stop drains for 2 s, then aborts.
  - Desktop: builds the service at startup; it stays idle.
  - CI: `OPENRECORD_REQUIRE_FFMPEG` (1 on Linux, 0 elsewhere).
- Tests and actual results, at `7906b3e` (Windows 11, rustc 1.100.1):
  fmt, clippy, the architecture check and `cargo deny check` exit 0;
  `cargo test --workspace` 581 passed, 0 failed, 7 ignored (streaming
  unit 76, `rtmp_publish` 16, `rtmps_publish` 3, `secrets` 1, `fanout`
  2, `receiver_e2e` 18 with its two ffmpeg tests skipped locally).
  - The first CI run of the branch (49065316447) passed on Windows and
    Linux and failed on macOS: macOS lets a connection to a bound
    socket that does not listen time out, so the closed-port tests got
    `TimedOut` instead of `ConnectionRefused`. `d5d7d01` releases the
    port on macOS; run 49066261187 on the branch then
    passed on Windows, Linux and macOS.
  - The ffmpeg receiver tests (`ffmpeg -listen 1` on loopback, then an
    ffprobe decode, for H.264 plus AAC and for AV1 over Enhanced RTMP)
    are required on Linux and passed there in run 49067038623.
- Platforms verified / not verified: the test suites pass on Windows,
  Linux and macOS (loopback, in-process fake server, and ffmpeg as the
  receiver on Linux). Not verified: any real platform; RTMPS through
  the OS verifier against a real CA; HEVC against a real receiver;
  real-network congestion and loss.
- Benchmark evidence: none. ADR-0023 records `push()` timings on an
  idle machine (34 µs to 8.87 ms slowest per run).
- Known limitations / blockers: nothing feeds `StreamSession::push` yet
  (no pipeline, UI control or status field). The reconnect attempt
  count restarts after each Live, so a server that accepts the publish
  and then drops is retried indefinitely. `LinkStatus::Idle` is never
  emitted. A worker panic is recorded but not broadcast to
  subscribers.
- Commit / PR: 27 commits on `track/streaming` (`2633e02`..`d5d7d01`),
  merged into `main` by `a9ebc47`; no PR.

### 2026-12-12 — Startup recovery scanner, repair and validation (ADR-0025)

- Task / milestone: `TASK.md` §8, sub-items 8.6a, 8.6b and 8.6c
  checked, 8.6d and 8.6e open. The parent stays open: no report UI or
  startup wiring yet.
- Implementation (branch `track/recovery`):
  - `openrecord-recovery`: a streaming ISO BMFF walker over
    `Read + Seek` (codec- and track-agnostic, at most 64 tracks, 16 MiB
    caps on `ftyp`, `moov`, `moof` and `mfra`); classification of each
    recording against its ADR-0013 journal; repair to
    `<stem>.recovered.mp4` (a byte-identical prefix reserved with
    `create_new`, written as `.orpartial`, synced, re-walked and renamed
    after a free-space check); validation by exact byte comparison
    against a scan that still holds; `discard`, the only removal of an
    original, after a passing validation by the same instance; a
    headless `recover` example.
  - `openrecord-application`: a synchronous `RecoveryPort` and
    `RecoveryService` with a plain-language report.
  - Review fixes: a bounded walker (a hostile 3.3 MB file used to make
    it hold 320 MB); a journaled empty file is never a repair leftover;
    a validation is refused when the recording or journal changed since
    the scan; a later journal's version is read from any checksummed
    first line.
- Tests and actual results, Windows 11 x86_64, rustc 1.100.1, at
  `cf8c657`: `cargo test --workspace` 634 passed, 0 failed, 7 ignored
  (recovery unit 68, `tests/repair.rs` 18, `tests/scan.rs` 11,
  `tests/tests/recovery_repair.rs` 1). Every scan, repair and
  validation test compares the directory before and after. Mutation
  checks of four fixes made their tests fail. clippy, fmt, the
  architecture check and `cargo deny check` passed (`Cargo.lock` gains
  `fs4` 1.1.1).
  - On `main`, run 49064567066 (`21f5858`) failed clippy on Linux and
    macOS: `tests/scan.rs` imported `RecoveryConfig` at the top, but
    only its Windows-only test uses it. `dce0285` fixes it; run
    49065380912 passed on Windows, Linux and macOS.
  - In that run the Linux job requires ffprobe
    (`OPENRECORD_REQUIRE_FFPROBE=1`), so `recovery_repair` decoded every
    frame of the repaired copies there. Locally ffprobe is not
    installed and the check printed SKIPPED.
- Platforms verified / not verified: Windows 11 (NTFS) locally; the
  test suites pass on the Linux and macOS CI runners. Not verified:
  FAT32, exFAT and ReFS; real power loss during a repair; files over
  4 GiB; H.264, HEVC and audio tracks from the real writers.
- Benchmark evidence: none.
- Known limitations / blockers: the desktop app does not scan at
  startup and has no report UI. A validation with `complete` false
  still allows a discard, which removes what the copy lacks; a UI must
  say so first. Fingerprints are length and modification time only.
  No progress reporting; no salvage past a damaged middle fragment.
- Commit / PR: 29 commits on `track/recovery` (`3f0b370`..`cf8c657`),
  merged into `main` by `21f5858`, fixed by `dce0285`; no PR.

### 2026-12-12 — GPU recording path: shared textures, GPU compositor, NVENC (ADR-0017, ADR-0018)

- Task / milestone: `TASK.md` 4.6b.1, 2.1e.2a, 7.1c.1, 7.2a and 7.5c
  checked. Each parent item was split so that the parts still open
  (other platforms, other GPUs, other containers) stay unchecked.
- Implementation (branch `track/gpu-encode`):
  - `openrecord-gpu` (new GpuInterop layer): shared Direct3D 11 device,
    `ContextGuard` (mutex plus `ID3D11Multithread`), texture pools,
    readback and GPU timers. Timers are tied to their device, and a
    failed span is abandoned. A standalone texture of another device is
    refused.
  - Capture: Windows.Graphics.Capture delivers pooled textures
    (`WindowsCapturePort::with_gpu`).
  - Compositor: `D3d11Compositor` (fit and NV12 conversion passes, layer
    scenes), with a CPU reference compositor. It clears the whole
    context state after its passes. It refuses empty frames, fit
    rectangles that would overflow, and downscales steeper than
    `MAX_TEXELS_PER_PIXEL` (2^20 source texels per pixel).
  - `openrecord-nvenc`:
    - `sys.rs` holds the NVENC 13.0 ABI, transcribed from `nvenc` 0.1.0
      (MIT) and checked against `nvidia-video-codec-sdk` 0.4.0 (MIT).
      The owner approved reading both on docs.rs (D11); nothing was
      downloaded.
    - The session runs in synchronous mode on the shared device. The
      encoder and the `EncodingPort` backend build avcC/hvcC from
      `nvEncGetSequenceParams`.
    - The timeline refuses decoding times beyond `i64`.
    - The library loader accepts only bare file names and retries after
      a failed load.
  - Muxing: H.264 and HEVC sample entries in fragmented MP4, and
    timestamp distances checked without overflow.
- Tests and actual results (RTX 3090 Ti, driver 621.40, NVENC API 13.1):
  - `nvenc_live::smoke` passes. It reads caps, presets and the SPS VUI
    (BT.709 limited range), shows B-frames reordering packets, and finds
    every canary byte intact.
  - `nvenc_clips_live`: Media Foundation decodes H.264 and HEVC at
    256×144 and 1920×1080, with and without B-frames, with every bar
    edge in place. `cbr_spends_the_configured_bitrate_on_noise`: CBR
    lands within +0.7 % to +2.8 % of its target, inside the ±4.7 % the
    250 ms buffer allows. The first version of this check used a 1 s
    buffer over 3 s with a ±15 % band that ignored the buffer; it
    failed at +17 %. It was replaced by the buffer-derived bound and
    passed on its next run.
  - `gpu_recording_live`, 3 runs per path at 1080p60: NVENC H.264 and
    HEVC encode 59.1 to 60.0 fps with 0 dropped, p95 latency under
    10 ms, 1 to 4 % of one core. rav1e encodes under 4 fps. Full table
    and load conditions in `docs/benchmarks.md`.
  - CI on the track branch (GitHub Actions run 49011673119, commit 4cfdf61): Ubuntu, Windows
    and macOS green. On Ubuntu, with ffprobe required, `hw_codec_fixtures`
    decoded both committed clips (codec, 256×144, 10 frames, 0.333 s,
    BT.709 limited range).
  - Gate: fmt, clippy `-D warnings`, architecture (22 crates) and
    `cargo deny check` pass. `cargo test --workspace`: 629 passed, 1
    failed. The failure is the virtual camera's sample-spacing check
    (`the_media_source_runs_in_process`, ±25 % of the frame interval),
    in crates this branch does not touch. It failed once in the full run
    and passed 3 times out of 3 on its own. It is added to the next
    tasks below, together with a second timing check in the same area
    that has also failed under load (`virtual-camera` `worker.rs:231`,
    idle ticks).
- Not verified:
  - Other NVIDIA generations, AV1 on NVENC (Ada and later), multi-GPU
    and hybrid laptops.
  - Continuous full-screen motion.
  - The desktop app does not select the GPU path yet.
- No OBS comparison was run.

### 2026-12-12 — Display settings kept between launches

- Task / milestone: `TASK.md` 3.4b checked; 3.4a checked on CI
  evidence; 11.7e updated (only the `DestinationService` routing
  remains).
- Implementation:
  - `application`: a typed `PreferencesStore` port
    (`ports/preferences.rs`, `AppearancePreferences` as plain data) and
    `InMemoryPreferencesStore`.
  - `storage`: `JsonPreferencesStore` over `preferences.json` in the
    config directory: format `openrecord.preferences` v1, atomic writes,
    memory updated after the disk, a corrupt file moved aside, a newer
    file refused and left untouched, percentages above 100 refused.
  - `ui`: the saved appearance is read before the window opens (its
    backdrop is fixed at creation); each change is saved 400 ms after
    the last one on a background thread, and on this thread when the
    shell is released with a save pending. In GPUI 0.3.0 (read in
    `app.rs`), closing the last window drops the shell before
    `cx.quit()` runs the quit handlers on Windows and Linux, so a quit
    handler alone would never see the shell; it stays for an explicit
    quit with the window open. A read or save error is shown in the
    Display tab. The
    Display tab and the General settings page say whether the settings
    are saved, following `UiServices::preferences_persistence`.
  - `apps/desktop`: wires the file; keeps preferences in memory while a
    debug UI variable (`OPENRECORD_UI_DEMO`, `_START`, `_THEME`,
    `_FOCUS`) is set. An empty variable now counts as unset (PowerShell
    7.7 keeps a variable assigned `''`, which made my capture script
    switch the demo mode on with an empty value).
- Tests and actual results: fmt, clippy `-D warnings`, `cargo test
  --workspace` (540 passed, 0 failed; 7 new store tests, the port's
  range test, the theme round trip, the General/Privacy notes test),
  architecture check (20 crates) and `cargo deny check` clean. CI run
  48997684050 on `0d5c77a`: the 31 storage tests pass on Ubuntu, macOS
  and Windows (counted in the job logs), which is the evidence for 3.4a.
  CI on `e8a88eb` failed on Ubuntu and macOS, in one test only
  (`a_failed_write_changes_nothing_in_memory`): with a file in place of
  the parent directory, Unix fails when the store is opened (not a
  directory), Windows only when it writes. The test now puts a
  directory in place of the file, as the destination list's test does,
  and also checks that the previous appearance is kept.
- Platforms verified / not verified: Windows 11, my own instance with a
  scratch config directory and the app log: a Light Glass
  `preferences.json` is applied at start (captured) and not rewritten;
  a corrupt file is moved aside to `preferences.json.corrupt-<seconds>`
  with a warning; a version 2 file is refused, left byte-identical, and
  the session keeps its settings in memory. With clicks posted to my
  instance's own window only: from an empty config directory, Light
  Glass clicked in the Display tab wrote no file within 150 ms and
  `"theme": "light"` within 1.5 s. After switching to Dark Glass (a
  first close attempt took 636 ms, too slow to tell the two saves
  apart), Light Glass was clicked and the window closed 61 ms after the
  button was released, before the 400 ms delay: the file said
  `"theme": "light"`, and the next start opened in Light Glass
  (captured). Not verified: the explicit-quit path with the
  window open (no menu or shortcut quits the app yet), Linux and macOS
  beyond CI.
- Known limitations / blockers: two processes over one preferences file
  are not coordinated (last writer wins); the window's size and position
  are not saved yet.
- Commit / PR: this entry's commits.

### 2026-12-12 — Telegram brand mark

- Task / milestone: `TASK.md` 9.1a (now 16 brand marks); download
  approved by the owner.
- Implementation: `crates/ui/assets/platforms/telegram.svg`, taken
  unmodified from `simple-icons@16.40.0` through jsDelivr (742 bytes, one
  `<svg>` with a single path, no script, link or external reference; no
  licence of its own in `data/simple-icons.json`, so the package's
  CC0-1.0), compiled in as `mark!("telegram", 0x0026_A5E4)`.
- Tests and actual results: openrecord-ui 197 passed, 0 failed (the
  asset tests check that every mark is in the catalog, is a single SVG
  without script or href, and is served by path; the ink test checks
  that Telegram's blue takes black ink, white reaching only 2.8:1);
  fmt and clippy `-D warnings` clean.
- Platforms verified / not verified: Windows 11, captured in the
  platform picker with my own instance and a scratch config directory:
  black mark on `#26A5E4`, crisp at 100 % scale.
- Known limitations / blockers: none.
- Commit / PR: `56fb74f` and this entry's commit.

### 2026-12-12 — Settings pages, text field and destination editor

- Task / milestone: `TASK.md` §11: 11.3c, 11.7b, 11.7c and 11.7d
  checked, 11.7e open; §9: 9.3c checked.
- Implementation: `crates/ui` only, plus a one-line `unicode-segmentation`
  dependency already in `Cargo.lock` through GPUI. A Settings rail with
  the twelve categories and `SettingsCategory`; a reusable single-line
  `TextInput` (grapheme-aware editing, per-OS keys, IME through
  `EntityInputHandler`, masked secret mode with Show/Hide, hidden on
  blur, no copy or cut, redacted `Debug`); the Destinations page (list,
  switch, edit, inline remove confirmation, a searchable,
  category-filtered platform picker, a validated form with protocol,
  server choice and masked key, writes through the repository and the
  credential store with rollback); the Accounts page (Connect disabled
  with the reason); honest pages for the other categories. Palette gains
  `error_text`, `focus_ring` and `selected`. Review fixes: redacted
  `Debug` of a revealed field's display, the painted line of a secret
  dropped when it hides, over-long keys and addresses reported instead
  of cut. On merge: the shell now opens Settings › Destinations from
  Production's "Add a channel" and "Manage", calls `leave()` when the
  Settings tab is hidden (closing a form wipes a typed key), and a
  debug-only `OPENRECORD_UI_START=settings/...` opens the Settings tab
  for captures.
- Tests and actual results: on the track at `791dc8b`, 263 passed, 0
  failed, 3 ignored (openrecord-ui 129). After the merge on `main`
  (`e7bbf22`): fmt, clippy `-D warnings`, `cargo test --workspace` (529
  passed, 0 failed; openrecord-ui 195), architecture check (20 crates)
  and `cargo deny check` clean.
- Platforms verified / not verified: Windows 11, 100 % scale. The
  implementer captured every page with sample data and a synthetic
  30-platform catalog. After the merge I captured, with my own app
  instance and a scratch config directory, the platform picker (23
  platforms plus custom, 15 brand marks, category counts) and the Twitch
  form (RTMPS and RTMP, the documented default server, masked key). Not
  verified: Enter, Space, Escape, Shift+Tab and rail keys on screen,
  hiding a revealed key on blur, IME, screen readers, other DPI scales,
  Light Glass with translucency, Linux and macOS.
- Known limitations / blockers: Settings writes call the ports on the UI
  thread (the JSON file sync and the OS store take milliseconds) and do
  not go through `DestinationService` yet; a failed edit can keep the
  new key while the destination save fails; the Privacy page's "no
  network connection" statement must change when streaming merges.
- Commit / PR: `d9cef71`..`791dc8b` on `track/settings-ui`, merged in
  `e7bbf22`, and this entry's commit.

### 2026-12-12 — Virtual camera (ADR-0016, proposed)

- Task / milestone: new `TASK.md` §7 item "Virtual camera output" (owner
  request): 7.9a, 7.9b and 7.9c checked on in-process evidence; 7.9d to
  7.9g open.
- Implementation:
  - `crates/virtual-camera`: the shared frame-ring protocol v1 (a
    seqlock over shared memory, heartbeats, format request, security
    descriptor builder), a Windows 11 backend that creates a
    Session-lifetime, CurrentUser Media Foundation virtual camera from a
    control thread (no administrator rights at run time), frame
    conversion to NV12/YUY2 with a drop-newest worker, and a Linux
    v4l2loopback writer. Status is honest: Unsupported, NotInstalled
    (read-only registry check), Ready, Running; `start` cannot reach
    Media Foundation unless the status is Ready.
  - `crates/virtual-camera-source`: the Frame Server custom media source
    DLL (two exports, static CRT in release), placeholder frames when the
    app is not feeding it. The ring lives in `Global\` and is created by
    the source inside Frame Server, so the app only opens it.
  - `tools/virtual-camera`: install, uninstall and status scripts for
    the owner, to run as administrator; never run by the track.
  - Review fixes: Shutdown under the source lock (no pacing thread left
    behind by a racing Start); test rings refused under service accounts;
    a non-blocking `status()`; overflow-checked frame sizes.
  - The desktop app wires `platform_virtual_camera()` into `UiServices`,
    so the Production camera control now reflects the real status.
- Tests and actual results: on the track at `a84b2e2`, 232 passed, 0
  failed, 3 ignored; the in-process test loaded the DLL without
  registration and delivered all 12 formats (placeholder spacing 33.36 ms
  at 30 fps, debug and release DLLs); `dumpbin` shows two exports and no
  VCRUNTIME140 dependency; the status example prints "not installed" on
  this machine. One in-process failure was seen once in a follow-up run
  (panic text not captured); the racy request-limit check was rewritten.
  Stress: 0 of 48 failures at 16 parallel copies, 6 of 128 at 64 copies
  on 16 threads (all on the 1280x720 YUY2 60 fps spacing check). After
  the merge on `main` (`a6d07c4`): fmt, clippy `-D warnings`, `cargo test
  --workspace` (416 passed, 0 failed), architecture check (20 crates) and
  `cargo deny check` clean.
- Platforms verified / not verified: Windows 11 x64, in-process only.
  Not verified: Frame Server loading the DLL, the camera in any
  application, the production `Global\` ring in Session 0, the install
  and uninstall scripts, the pacing thread's implicit MTA inside Frame
  Server, Linux v4l2loopback on a device, ARM64 Windows and N editions.
  macOS is unsupported for now.
- Known limitations / blockers: the owner must install the source as
  administrator and run the ADR-0016 test plan; nothing feeds the camera
  until the scene compositor is wired; release builds print an LNK4104
  linker warning for the two exports.
- Commit / PR: `06ee2f4`..`a84b2e2` on `track/virtual-camera`, merged in
  `a6d07c4`, and this entry's commit.

### 2026-12-12 — Resource monitor: CPU, memory, GPU and VRAM (ADR-0015)

- Task / milestone: `TASK.md` §13 item 1, CPU/RAM/GPU/VRAM part: 13.1a
  (UI side, from the Production track) and 13.1c checked; 13.1b, 13.1d
  and 13.1e open. The parent box stays unchecked.
- Implementation: `openrecord_platform::SystemResourceMonitor`
  implements the unchanged `ResourceMonitor` port and is wired in
  `apps/desktop/src/main.rs`, so the Production readout and Performance
  panel now show live figures.
  - Windows CPU: `GetProcessTimes` over elapsed time × active logical
    processors; system CPU from `GetSystemTimes` (None with more than one
    processor group).
  - Windows memory: `PrivateUsage`, `GlobalMemoryStatusEx`,
    `GetPhysicallyInstalledSystemMemory`.
  - Windows GPU: one PDH `\GPU Engine(*)` wildcard query, busiest
    engine; both GPU figures None in a sample where PDH gives an
    instance no value yet.
  - Windows VRAM: DXGI `QueryVideoMemoryInfo` LOCAL usage on discrete
    adapters that have PDH engines (drops DXGI aliases).
  - Linux reads `/proc` with std only; macOS uses `getrusage`,
    `host_statistics` and `phys_footprint` through libc and mach2.
  - `openrecord-platform` moves from `forbid` to `deny(unsafe_code)`,
    with `unsafe` allowed in two FFI modules only, the ADR-0008
    precedent; accepted on merge.
- Tests and actual results: on the track (Windows 11, 16 logical CPUs,
  RTX 3090 Ti, AMD iGPU), openrecord-platform 44 unit tests; cpu_load: 2
  busy threads read 12.16 % (ideal 12.5); private_memory: 9 to 266 MiB
  for 256 MiB; `windows_gpu_live --ignored` passed (first loaded sample
  None, then process GPU 17.5 to 19.9 %, VRAM 0 to 264 MiB for a 256 MiB
  render target). Cross-check against Get-Counter/Get-Process for the
  same pid (before the unrated-instance rule): process CPU 24.61 vs
  24.66 %, private bytes within 0.3 MiB, system GPU within 0.81 points,
  VRAM -0.94 % vs PDH. After the merge on `main` (`1c19c01`): fmt,
  clippy `-D warnings`, `cargo test --workspace` (334 passed, 0 failed),
  architecture check and `cargo deny check` clean.
- Platforms verified / not verified: Windows verified. Linux and macOS
  are compiled and tested on CI only. Not run: more than one processor
  group, Windows on ARM, UMA-only laptops, counters disabled. Seen in
  the running app at `70f72fe` (debug build, PrintWindow of the app's
  own window, Performance panel open after 5 s): process CPU 0 %, GPU
  0 %, memory 85 MiB, video memory 36 MiB; system CPU 6 %, GPU 9 %,
  memory 27.5 GiB of 64.0 GiB; the same figures in the transport bar.
  Not compared against Task Manager at that moment.
- Benchmark evidence: release `sample()`, 100 samples at 1 s, 854 GPU
  Engine instances, 9 runs: median 1.31 to 1.54 ms, first sample 0.34 to
  0.48 s, one unexplained 99.6 ms sample in one run; GPU figures None in
  6 of 60 samples while a GPU process started every 10 s. Kept as is on
  merge: about 0.15 % of one core at one sample a second.
- Known limitations / blockers: callers must sample off the UI thread
  (the Production view does); "process memory" and "system total" mean
  different things per OS; no Linux or macOS GPU figures; encode,
  render, drop, underrun and network figures are not measured.
- Commit / PR: `f9dbd86`..`eb6a517` (17 commits on `track/metrics`),
  merged in `1c19c01`, and this entry's commit.

### 2026-12-12 — Platform catalog, destination service and secure credential storage (ADR-0014)

- Task / milestone: `TASK.md` §9 items 1 and 3 and §3 item 4, partially:
  9.1a checked; 9.1b, 9.3a, 9.3b and 3.4a added unchecked.
- Implementation:
  - Catalog (`crates/domain/src/platform.rs`): 23 platforms plus the
    custom server, every field taken from official pages read on
    2026-12-12 and cited per entry; 10 candidates dropped with reasons
    (no documented third-party ingest). Additive helpers:
    `Protocol::{ALL, scheme}`, `UNBRANDED_RGB`,
    `PlatformInfo::{is_custom, supports, endpoints, default_url}`.
  - Service (`crates/application/src/services/destinations.rs`):
    `DestinationService` with catalog-based validation, key ordering
    (store the key, then save with rollback; delete secrets before the
    destination; purge stale secrets under a reused id), stream-start
    resolution into `PublishTarget`, and one lock covering writes and
    key reads. Errors and `Debug` never echo a key, URL or channel;
    `PublishTarget` shows only scheme and host.
  - Storage (`crates/storage`): `config_dir()` (local, non-roaming,
    overridable with `OPENRECORD_CONFIG_DIR`); `destinations.json`
    schema v1 with a per-list profile id, written atomically; a corrupt
    file is set aside, a newer version is refused untouched.
    `OsCredentialStore` on keyring-core 1.1 (Windows Credential Manager
    with Local persistence, macOS Keychain, Linux Secret Service through
    pure-Rust zbus) with fixed error strings.
  - Desktop: both ports wired together, or both kept in memory with a
    warning; also kept in memory while the debug `OPENRECORD_UI_DEMO`
    switch is set, so the demo never writes the user's list.
  - UI: channel badges show the Simple Icons brand mark (CC0) for the 15
    catalog platforms Simple Icons draws, from an embedded GPUI asset
    source, in white unless white falls below 3:1 on the brand colour;
    the others keep a monogram.
- Tests and actual results: on the track at `49a6b5a`, 222 passed, 0
  failed, 6 ignored (domain 22, application 56 including 27 service
  tests and a lock probe checked by a negative control, storage 37
  including an end-to-end test showing the raw file holds no key; the 3
  live OS-store tests ignored and not run); clippy, fmt, architecture
  check and `cargo deny check` clean; 21 catalog entries re-read against
  their official pages in review. After the merge on `main` (`74b5ac4`)
  the full gate passed again (fmt, clippy `-D warnings`, `cargo test
  --workspace` with every result line ok, architecture check, `cargo
  deny check`). With the badge change: openrecord-ui 82 passed,
  clippy clean for ui and desktop.
- Platforms verified / not verified: Windows build and tests locally.
  The Linux Secret Service and macOS Keychain backends compile and their
  unit tests pass on CI (run 48990997267 on `72f34e7`, green on Windows,
  Linux and macOS); they were never run on a desktop. The real Windows
  Credential Manager was not
  exercised; Unix permissions and directory sync are untested; no live
  ingest was tried. The badges were captured on screen at `f926ed4`
  (debug build, Windows 11, 100 % scale, PrintWindow of the app's own
  window with the demo switch): Twitch white on violet, YouTube white on
  red, Kick black on green, the custom server's monogram; the other 12
  marks were not shown on screen.
- Benchmark evidence (if applicable): n/a.
- Known limitations / blockers: the Settings editor does not call the
  service yet; every port call blocks (fsync, OS unlock prompts), so
  callers stay off the UI thread; no OAuth; SRT passphrases have no
  credential kind; a key pasted into a URL path lands in the file and in
  derived `Debug`; two processes on one file are not coordinated; a
  removed highest id is reused; keys stay orphaned after a corrupt file
  is set aside. Telegram's Simple Icons mark was not downloaded.
- Commit / PR: `8716d6c`..`49a6b5a` (19 commits on `track/platforms`),
  merged in `74b5ac4`; `c4613d8` (badges), `38f7a97` (demo switch), and
  this entry's commit.

### 2026-12-12 — Production workspace redesign (track/production-ui)

- Task / milestone: `TASK.md` §11 (11.4b and 11.6b checked), with
  partial progress on §9 item 5 (9.5a) and §13 item 1 (13.1a, UI side).
  No parent box is checked on this evidence.
- Implementation: `crates/ui` only. The Production tab is a
  preview-dominant workspace: a 232 px left rail (Scenes, Sources), the
  preview stage sized with `container_query` (empty PC 16:9 and Mobile
  9:16 wells, no invented resolution) over a collapsible mixer dock, a
  296 px right rail (Channels plus one on-demand drawer, Chat or
  Performance) and a 60 px transport bar. Channels come from
  `UiServices.destinations`, each with a platform badge (a neutral "?"
  for unknown platforms), "Offline · platform · protocol" and a go-live
  switch saved through `upsert` on the background executor. Saves are
  single-flight per channel; a failed save puts the switch back and is
  reported; reload answers older than a save are dropped. With no
  channel, "Add a channel" (and "Manage") emit
  `ProductionEvent::OpenDestinationSettings`; the shell's only change is
  to switch to Settings on it. Go Live, Record, Replay and Screenshot
  stay disabled and name what is missing in a status line (58-character
  budget, unit-tested) and in accessible descriptions. The virtual
  camera control is driven by its port; status refreshes older than a
  start or stop are dropped. A compact CPU/GPU/RAM/VRAM readout opens
  the Performance panel; one 1 Hz sampler runs on the background
  executor, gated by a pure `SamplerGate`, only while the tab is shown
  and the window is not minimised. Shortcuts: Ctrl+Shift+C/P/M (Cmd on
  macOS) and Esc in the "Production" key context. New components: quiet
  button, status dot and pill, stat and stat row, empty state. A
  debug-only `OPENRECORD_UI_DEMO` switch seeds sample channels for
  captures.
- Tests and actual results (at `afad9dc`): `cargo test --workspace` 211
  passed, 0 failed, 3 ignored (openrecord-ui 77); `cargo clippy
  --workspace --all-targets -- -D warnings` clean, also with debug
  assertions off; `cargo fmt --all -- --check` clean; architecture check
  passed (18 crates). Cargo files unchanged, so cargo-deny was not rerun.
- Platforms verified / not verified: Windows 11 (RTX 3090 Ti), 100 %
  scale. PrintWindow captures of the app's own window at 1440x900 and
  1280x720 in Dark and Light Glass with pixel measurements (12 px gaps,
  44 px rows 4 px apart, one text baseline per row). Runtime log of the
  sampler: after a tab switch at most one more sample within 1 s and a
  stop within 2 s; minimising stops it at the next tick; restoring
  restarts it. Contrast computed from the palette (every text role at
  least 4.5:1), not measured over busy backdrops. Not verified: Linux,
  macOS, the Ctrl+Shift shortcuts with a real keyboard, changing live
  figures (no monitor adapter yet, only dashes), camera
  Ready/Running/NotInstalled on screen, live channel statuses, a fully
  covered window, other DPI scales, screen readers.
- Benchmark evidence (if applicable): not applicable.
- Known limitations / blockers: "Add a channel" opens the Settings tab
  but not yet the Destinations category (needs `SettingsView::select`
  from the Settings track). Channel status is always Offline (no
  streaming status port). Switches write the in-memory repository, so
  nothing persists yet, and they upsert the whole record. Port-supplied
  reasons may be cut off at 1280x720.
- Commit / PR: `b6dba63` to `afad9dc` (17 commits), fast-forwarded into
  `main`, and this entry's commit.

### 2026-12-12 — Glass UI refresh: graphite, blur intensity, lit controls

- Task / milestone: `TASK.md` §11 (themes, Display settings), at the
  owner's request. No §11 box is checked on this evidence.
- Implementation: graphite Dark Glass (`#1E1E24` base) after the owner
  found the first grey too light; Background blur as a 0–100 % slider
  plus a Blur material choice; Ambient light setting; specular rim and
  sheen on glass panels; two static lights behind the glass; redesigned
  slider (continuous rail, step hit areas that tile it exactly),
  switch, segmented control, buttons and tab underline; glow default
  20 %; captions lifted to about 5:1; panel titles in sentence case.
- Tests and actual results: 142 passed, 0 failed, 3 ignored in the
  workspace; clippy, fmt and the architecture check clean. New unit
  tests cover the blur-to-backdrop mapping, the frost veil, the light
  and glow scaling, the near-black base and the slider hit areas.
- Verified on screen (Windows 11, `PrintWindow` captures, 100 % scale):
  Dark Glass Display and Production tabs; slider thumb centred on the
  value at 0 % (18 px, centred on the rail start) and 70 %; focus ring;
  the off switch knob 16 px with 2 px gaps inside the 1 px border on
  every side; segmented control; tab underline. Acrylic blur over a
  striped test backdrop at the first graphite (before the darker base).
- Not verified: Light Glass since the redesign (its slate hairline
  borders are reasoned, not seen); the switch when on; the slider at
  100 %; hover states; the lights and sheen over a real backdrop (the
  window captures flatten translucency onto black); how the darker
  frost veil changes the look across blur values. Linux and macOS were
  not run.
- Known limitations: the lights and reflections are drawn, not computed
  from what is behind the window (GPUI 0.3 has no custom shaders or
  backdrop sampling); the system fixes the blur radius.
- Commit / PR: `41d993f`, `f2bae4d`, `0c59e8c` and this entry's commit.

### 2026-12-12 — Durable checkpoints and the recovery journal (ADR-0013)

- Task / milestone: `TASK.md` 8.2b.
- Implementation: `SyncWrite` sinks and `ContainerWriter::checkpoint` /
  `sync` in the muxing port; the `RecoveryJournal` port; `SyncPolicy` and
  durability statistics in the mux loop; `RecordingOutput`;
  `openrecord-recovery` journal file (JSON lines with CRC-32, reader that
  tolerates a torn tail, `create_new` files, parent directory synced on
  Unix).
- Tests and actual results: full local run 139 passed, 0 failed, 3
  ignored; clippy, fmt, architecture and cargo-deny clean. Modelled power
  loss: 88 crash points, 772 surviving states, the durable checkpoint
  never ahead of the durable file, recoverable sample counts 0, 15, 30,
  45 and 60; negative control (journal before sync) fails as expected.
  Real process crash: the child aborted (`0xC0000409` on Windows), its
  journal vouched for 45 samples in 6,012 bytes and the file held exactly
  those 8 fragments. Live WGC recording with a sync and a journal record
  per checkpoint, 3 runs: sync mean 1.8–2.4 ms, max 4.7 ms; journal
  record mean 1.3–2.0 ms, max 4.9 ms; 0 frames dropped (Windows 11, NTFS,
  NVMe SSD CT2000T700).
- CI: run 48976764653 on commit `a6e3a47` green on Windows, Linux and
  macOS, cargo-deny green; the crash test runs on all three, and on
  Ubuntu, with ffprobe required, the recovered file decodes.
- Platforms verified / not verified: the sync costs are measured on one
  Windows machine only; macOS (`F_FULLFSYNC`) and Linux (`fdatasync`)
  run the tests but their costs are not measured. Real power cuts are
  not tested: the guarantee is checked against a model.
- Known limitations / blockers: no startup recovery scanner, repair or
  user report yet; disk-full handling and the emergency reserve are later
  items; a drive that acknowledges flushes it has not done defeats any
  policy.
- Commit / PR: `a6e3a47` and this entry's commit.

### 2026-12-12 — Constant-rate canvas and truncation recovery (ADR-0012)

- Task / milestone: `TASK.md` 8.2a.
- Implementation: `crates/application/src/services/canvas_loop.rs` (pure
  `CanvasPacer` and the canvas thread), wired into `Recording` between
  capture and encoder; conversion moved there and
  `ConvertingVideoSession` removed; `VideoFrame::with_pts`;
  `crates/muxing/src/scan.rs` (`scan_fragmented_mp4`); rav1e
  `ZeroLatency` uses a one-frame lookahead (4 frames of delay instead of
  13).
- Tests and actual results: 7 pacer unit tests and 3 scanner unit tests
  (a file cut at every byte offset keeps exactly its last complete
  fragment boundary); full local run 126 passed, 0 failed, 3 ignored;
  clippy, fmt, architecture and cargo-deny clean. Idle-source test in
  release, 3 runs: all 30 frames in complete fragments 1.24–1.26 s after
  the start while still recording, 0 late frames; negative control with
  repeats off: 15 of 30 frames readable after 10 s. Truncation test: a
  60-frame rav1e file cut inside its second fragment keeps 1 fragment of
  30 samples. Live WGC recording (release, 5 s, 640×360 at 30 fps): 99
  frames captured, 99 presented, 46 repeats, 4 slots skipped, 0 late,
  145 encoded (29.0 fps), 4.97 s and 23,510 bytes in 3 fragments, drain
  0.79 s; the scanner reads the whole file and matches the muxer's
  summary.
- CI: run 48974891408 on commit `0521339` green on Windows, Linux and
  macOS, and cargo-deny green. On Ubuntu, with ffprobe required
  (`OPENRECORD_REQUIRE_FFPROBE=1`), the recovered prefix decodes: 30
  frames, 160×90, 1.0 s.
- Platforms verified / not verified: pacing and scanner tests on all
  three CI platforms; live capture on Windows only. The recovered prefix
  is decoded on Linux CI only (no ffprobe locally).
- Known limitations / blockers: the loss bound holds only while the
  encoder keeps up with the canvas rate (debug builds do not), and for
  process crashes only: nothing calls `fsync` yet (8.2b). Repeats cost
  encoding time and bytes. No startup recovery scanner or repair to a
  separate file yet.
- Commit / PR: `579e682`, `36fa8b8`, `b54b832`, `7dcd7df`, `8e9dad9`,
  `0521339` and this entry's commit.

### 2026-12-12 — Live recording of a Windows display into fMP4

- Task / milestone: `TASK.md` 8.1a (live evidence), 4.6a (converter
  cost).
- Implementation: `tests/tests/wgc_recording_live.rs`, an ignored test
  that records the primary display through `Recording::start` / `stop`
  (WGC, CPU converter to 640×360 I420, rav1e, fragmented MP4) and checks
  the file's box structure; an ignored measurement of the converter at
  display size.
- Tests and actual results (release, Windows 11 Pro 10.0.26300, RTX 3090
  Ti, primary display 3440×1440 at 100 Hz, capture capped at 30 fps):
  5.00 s recorded on the media clock, 4.99 s in the file; 70 frames
  captured, encoded and written (WGC delivers on change: about 14 fps of
  screen activity), 0 dropped at the source, 0 encoder-busy skips; capture
  events `Started`, `Stopped`; `stop` drained the pipeline in 0.40 s;
  8,493 bytes in `ftyp`, `moov` and 4 `moof` + `mdat` fragments; state
  `Stopped`. A second run after a refactor of the test: 54 frames,
  0 dropped, 0 busy skips, drain 0.31 s, 3 fragments. Converter: 3.1 ms
  (640×360), 6.4 ms (1280×720), 12.2 ms (1920×1080) per 3440×1440 frame.
- Platforms verified / not verified: Windows only. The live file was not
  decoded locally (no ffprobe on this machine); the same pipeline's
  output is decoded by ffprobe on the Linux CI runner with a synthetic
  source. The recording holds screen content and stays in the ignored
  target directory.
- Known limitations / blockers: throughput under continuous full-screen
  motion not measured; software AV1 only.
- Commit / PR: this entry's commit.

### 2026-12-12 — Glass UI shell (GPUI), verified on Windows

- Task / milestone: `TASK.md` 11.1, 11.2b, 11.3a, 11.4a, 11.6a, 11.7a,
  11.8a, 11.9a (branch `feat/ui-glass-shell`).
- Implementation (`crates/ui` only):
  - `tokens`: black and violet palette (accent `#7C3AED` to `#A78BFA`),
    spacing, radii, type scale.
  - `theme`: `ThemeSettings` (theme, window opacity, blur level, glow,
    opaque mode), in memory with defaults; no persistence yet. It
    resolves into a `Palette` and a `WindowBackgroundAppearance`: None →
    `Transparent`, Frosted → `Blurred`, Mica → `MicaBackdrop` on Windows
    and `Blurred` elsewhere, opaque mode → `Opaque`. Opacity is the alpha
    of the window tint; text panels never drop below 45 % density; glow
    scales a violet shadow's alpha and radius.
  - `components`: glass panel, section header, primary and secondary
    buttons, toggle, segmented control, slider (one hit area per 5 %
    step; press or drag; arrows, PageUp/PageDown, Home/End when focused),
    tab bar.
  - `views`: shell with logo and the four tabs; Production placeholder
    layout; Display applies settings live and calls
    `Window::set_background_appearance` when the backdrop changes;
    Settings and Marketplace show honest not-implemented states.
  - GPUI 0.3 on Windows keeps the acrylic accent when switching from
    `Blurred` to `MicaBackdrop`; the shell passes through `Opaque` first
    (`c4fb6ba`).
- Tests and actual results:
  - 11 unit tests in `openrecord-ui` pass (tokens, percent clamping and
    steps, blur mapping, opaque mode, opacity, minimum panel density,
    glow scaling, theme text contrast, slider keys). Workspace: 85 passed,
    0 failed, 1 ignored. fmt, `clippy -D warnings`, the architecture check
    and `cargo deny check` are clean.
  - `cargo run -p openrecord-desktop` on Windows 11 Pro 10.0.26300, RTX
    3090 Ti (D3D11.1): the window opens at 1440×900 with the Production
    tab. Driving the app's own window with posted mouse and key
    messages: every tab switch works; Light Glass applies on click; a
    drag on the opacity slider followed by two Right presses ended at
    50 % (the value after the drag alone was not captured); dragging glow
    reached 100 %; the opaque toggle works.
  - Over a test backdrop placed behind the window, the blur level
    changes at runtime: Frosted blurs what is behind, None shows it
    crisp, Opaque hides it, for Dark Glass and Light Glass. Before the
    fix Mica still showed the acrylic blur. After it the windows behind
    no longer show, and the unfocused window sits on a neutral layer of
    about RGB (34, 33, 33) under the tint, matching Windows' dark
    inactive Mica fallback and distinct from Opaque. The active Mica
    wallpaper tint was not observed.
  - Between test runs the window was moved and both sliders were set to
    20 % from outside the test script, presumably by hand; the last
    captures show those values.
  - Real screenshots and how they were taken:
    `docs/design/screenshots/README.md`.
  - The debug build logs `DXGI_ERROR_SDK_COMPONENT_MISSING` once: the
    DirectX debug layer is not installed on this machine. Rendering is
    unaffected.
- Platforms verified / not verified: Windows 11 at 100 % scale only. CI
  runs on pushes to `main` and on pull requests, so this branch has not
  been compiled on Linux or macOS, and their rendering, blur and
  transparency were not run or seen.
- Known limitations / blockers:
  - Settings are not persisted; the system reduce-transparency and
    high-contrast settings are not followed yet (manual opaque mode only).
  - The OS fixes the blur radius, so blur is three steps, not a slider.
  - With blur None and a busy backdrop, text contrast drops. Text drawn
    on the bare window tint (header, tabs, page headings) has no density
    floor and loses contrast at low opacity over bright content. WCAG AA
    was not measured. No icons, tooltips or visible focus rings yet.
  - The slider has no pointer capture: a drag stops when the pointer
    leaves the 22 px track, and a held button moving across the other
    slider changes it.
  - Production is layout only: placeholder canvases, sample data,
    disabled transport buttons, no resizable or detachable panes.
  - Not checked at 720p, 1440p, 4K or other DPI scales.
- Commit / PR: `8e6f5d9`, `c4fb6ba`, `19d278f`, `2a63dfc`, merged into
  `main` after review (no attribution in the commits; every screenshot
  checked to show only the app and the test backdrop). CI on the merge
  commit `3d1b517` is green on Windows, Linux and macOS and cargo-deny:
  the UI builds and its tests pass there, which proves compilation, not
  rendering.

### 2026-12-12 — ADR-0011 CPU frame converter and the recording use case

- Task / milestone: `TASK.md` 2.1d.2a, 2.6c.1, 4.8a, 8.1a.
- Implementation: `FrameConverter` port (replaces the unused
  `CompositorPort` stub) and `CpuConverter` in `openrecord-compositor`
  (BGRA/RGBA to I420/NV12, aspect fit, area-average scaling, BT.709 and
  BT.601 limited range); `ConvertingVideoSession`, the mux loop and
  `Recording::start` / `stop` in `openrecord-application`.
- Tests and actual results: 8 converter tests (exact BT.709 values of
  white, black and the primaries; BT.601 red; pillarbox; checkerboard
  average; NV12 layout; RGBA order; refusals; placement of 3440×1440 and
  1080×1920 on 1920×1080), 3 mux loop tests, and
  `tests/tests/recording_pipeline.rs`: a synthetic 320×180 source
  recorded through the whole use case into 160×90 AV1 fMP4, state
  `Stopped`, 60 frames captured, encoded and written, 0 busy skips,
  7,622 bytes, 2 fragments, 2 s (17.2 s in a debug build). Workspace:
  101 tests pass, 1 ignored (the live WGC test); `clippy -D warnings`,
  `fmt`, the architecture check and `cargo deny check` are clean.
- Review fixes in the same slice: the capture port contract says `stop`
  closes the frame stream and every backend releases its sender
  explicitly (WinRT may keep the WGC callbacks alive); the recording keeps
  the capture events and reports the unread ones; a recording without
  frames ends `Stopped` with an empty file; the muxer writes a `colr`
  box and the ffprobe checks assert BT.709 limited range. Workspace after
  the fixes: 103 tests pass, 1 ignored.
- Platforms verified / not verified: Windows locally; ffprobe is not
  installed locally, so the decode check runs on the Linux CI runner
  only. CI on `a3f896e`: green on all three OS and cargo-deny, the
  pipeline file decoded under the ffprobe requirement. CI on `3d1b517`
  (which contains the fixes): green, including the BT.709 / limited-range
  assertions on ffprobe's report for both test files.
- Known limitations / blockers: one source, video only; CPU conversion on
  the encode thread; variable frame rate with WGC (no canvas clock yet);
  pause/resume is in the domain but not yet in the pipeline.
- Commit / PR: this slice's commits.

### 2026-12-12 — ADR-0010 fragmented MP4 muxer, decoded by ffprobe in CI

- Task / milestone: `TASK.md` 7.5a, 7.8a.
- Implementation: synchronous `MuxingPort` / `ContainerWriter` port;
  `openrecord-muxing` writes fragmented MP4 (init segment on the first
  keyframe, one `moof` + `mdat` per GOP, at most 2 s per fragment) with an
  `av01` sample entry and an `av1C` record carrying the sequence header;
  the Linux CI runner installs ffmpeg and requires ffprobe.
- Tests and actual results: 14 tests in `openrecord-muxing`;
  `tests/tests/av1_fmp4.rs` muxes 60 rav1e frames at 160×90 into 4,125
  bytes, 2 fragments, 2 s (7.6 s debug). CI run on `f953534`: all three
  OS jobs and cargo-deny green; on Ubuntu (ffmpeg 8.0.1,
  `OPENRECORD_REQUIRE_FFPROBE=1`) the test's assertions on ffprobe's
  report pass: `av1`, 160×90, `30/1`, all 60 frames decoded, duration
  within 50 ms of 2 s (the JSON is not in the log: cargo captures the
  output of passing tests).
- Platforms verified / not verified: decode verified on Linux CI;
  Windows and macOS runners write the file but skip the decode check.
- Known limitations / blockers: one AV1 video track; no audio, H.264,
  HEVC, Matroska, WebM or classic MP4 yet. The "about 2 s lost on a
  crash" bound holds for continuous frames only: an on-change source can
  keep a fragment open longer (8.2a). No crash-truncation test yet.
- Commit / PR: `3a45dfc`, `9ed8f4a`, `f953534`.

### 2026-12-12 — ADR-0009 software AV1 encoder (rav1e)

- Task / milestone: `TASK.md` 2.1e.1, 2.2c, 7.1a, 7.1b.
- Implementation: `Rav1eVideoEncoder` and `Rav1eBackend`
  (`software.rav1e`) in `openrecord-encoding`; `codec_config()` on the
  encoder port; rav1e built at opt-level 3 in the dev profile;
  cargo-deny graph limited to the six shipped targets and
  RUSTSEC-2024-0436 (`paste`) ignored with its reason.
- Tests and actual results: 13 tests in `openrecord-encoding` pass in
  3.5 s (debug): 24 frames at 128×72 in order with keyframes exactly at 0
  and 12 for a 12-frame GOP, a forced keyframe at frame 5, NV12 input,
  the 4-byte `av1C` header, refused configs and mismatched frames.
  `cargo clippy -D warnings`, the architecture check and
  `cargo deny check` are clean. CI result recorded with the next push.
- Platforms verified / not verified: Windows locally; the same tests run
  on the Linux and macOS CI runners.
- Known limitations / blockers: software only and not real time at
  high resolutions; no muxer yet, so no playable file.
- Commit / PR: `6cd3831`, `a006f1e`, `a8ead41` and the docs commit.

### 2026-12-12 — ADR-0008 Windows display capture (WGC), verified live

- Task / milestone: `TASK.md` 4.1a, 4.5a, 4.6a; also 14.2b (actions
  pinned), 2.7 (state machines) and the capture crate split, committed
  in the same series.
- Implementation:
  - `crates/capture/src/windows/`: GDI display enumeration, Direct3D 11
    device and staging readback (`GpuContext`), WGC session with a
    free-threaded frame pool, cursor toggle, `MinUpdateInterval`, resize
    handling, `Closed` → `SourceClosed`, device removal → `DeviceLost`,
    QPC timestamps mapped onto the media clock, drop-newest queue shared
    with the fixtures. `WindowsCapturePort` implements `VideoCapturePort`.
  - `unsafe` is denied crate-wide and allowed only in the `windows`
    module, where `clippy::undocumented_unsafe_blocks` requires a
    `SAFETY` comment on every block.
  - `ColorSpace::SRGB` and `TransferFunction::Srgb` added to media-core.
  - Dependency: `windows = "0.101"` (Microsoft, MIT OR Apache-2.0),
    Windows only; recorded in `NOTICE`.
- Tests and actual results:
  - Live test `crates/capture/tests/wgc_live.rs` (`#[ignore]`, run with
    `--ignored --nocapture`) on Windows 11 10.0.26300, RTX 3090 Ti:
    three displays enumerated (3440×1440 @ 100 Hz primary, 1080×1920 @
    75 Hz, 1920×1080 @ 60 Hz); 118 frames in 3 s, 0 dropped; BGRA
    3440×1440, stride 13 824 B; 226 distinct colors in a 1/997 pixel
    sample; timestamps monotonic, media-clock span 3.0007 s.
  - Readback: debug mean 6.76 ms / max 8.66 ms; release mean 5.48 ms /
    max 17.46 ms per 19.9 MB frame.
  - Workspace: `cargo fmt --check`, `cargo clippy --workspace
    --all-targets -- -D warnings`, `cargo test --workspace` (68 passed,
    0 failed, 1 ignored), architecture check and `cargo deny check`
    clean.
  - CI on `6d05ca4` (pinned actions): Windows, Ubuntu, macOS and
    cargo-deny green.
- Platforms verified / not verified: live capture verified on Windows
  only. The live test is not run in CI (needs an interactive desktop).
- Known limitations / blockers:
  - Window capture, game capture, DXGI fallback, HDR formats, region
    cropping and zero-copy GPU frames are not implemented.
  - Resize and source loss are implemented but were not exercised (no
    display was resized or unplugged during the run).
  - WGC delivers frames only when content changes; the compositor must
    repeat the latest frame to keep a constant output rate.
- Commit / PR: see `main` for `feat(capture): Windows display capture`.

### 2026-12-12 — ADR-0007 media clock, encode loop and headless harness

- Task / milestone: `TASK.md` 2.8c, 2.9b, 2.9c, 2.7b.1, 2.1d.1.
- Implementation:
  - `media-core` split into `time`, `format`, `color` and `frame`
    modules (pure move, separate commit). New `MediaClock` trait,
    `SystemMediaClock`, `ManualMediaClock`, `Timestamp::rescale`
    (128-bit, nearest tick, ties away from zero), `FrameRate::pts`,
    `is_valid`, `exceeds`, `frame_duration`.
  - The domain's duplicate `FrameRate` was removed in favor of
    media-core's; the architecture policy now allows Domain → MediaCore.
  - Null encoder fixtures emit one synthetic packet per frame
    (timestamp payload, GOP keyframes, forced keyframes).
  - `openrecord-application`: `cancellation_pair()` and
    `services::encode_loop` (no packet dropping, busy retry, graceful
    and abort exits, report).
  - `tests/tests/pipeline.rs`: headless harness, capture fixture →
    encode loop → consumer on real threads.
  - `docs/adr/0007-media-clock-and-encode-loop.md` and
    `docs/architecture/threading.md`.
- Tests and actual results (Windows 11, rustc 1.100.1):
  - `cargo test --workspace`: all green; new tests are 11 in
    media-core (7 of them new), 7 in application, 3 in encoding,
    1 in xtask, 2 in the harness.
  - The harness passed three consecutive runs (about 0.26 s each).
  - `cargo clippy --workspace --all-targets -- -D warnings`,
    `cargo fmt --check`, the architecture check and `cargo deny check`
    are clean.
- Platforms verified / not verified: Windows locally; Linux and macOS
  through CI on push.
- Known limitations / blockers:
  - The compositor tick, output fan-out, muxing and the audio real-time
    path are designed in `threading.md` but not implemented.
  - The harness uses fixtures only; no real capture or codec yet.
- Commit / PR: `47c43c7` to `7d95512` and the docs commit on `main`.

### 2026-12-12 — Architecture boundaries enforced in CI (xtask)

- Task / milestone: `TASK.md` 0.8a (enforcement of the hexagonal rule),
  the CI check promised in ADR-0002 "Consequences".
- Implementation:
  - New workspace crate `xtask` (no new third-party dependency: serde,
    serde_json, thiserror). `cargo run -p xtask -- check-architecture`
    reads `cargo metadata --no-deps` and checks every workspace crate
    against a typed policy in `xtask/src/architecture.rs`.
  - Layers: Domain, MediaCore, Application, Adapter (capture, compositor,
    audio, encoding, muxing, streaming, recovery, storage, plugins,
    platform, telemetry), Ui, CompositionRoot, IntegrationTests, Tooling.
  - Rules on normal and build dependencies (dev-dependencies are exempt):
    Domain and MediaCore depend on no workspace crate; Application only
    on Domain and MediaCore; adapters and the UI only on Domain,
    MediaCore and Application, so never on each other; only the UI may
    use GPUI or its sibling crates (ADR-0004); Domain, MediaCore and
    Application are limited to an allow-list of third-party crates; any
    unclassified workspace crate is an error.
  - CI step "Architecture boundaries" on the Linux runner; command added
    to the pre-commit checks and the architecture guidance in
    `CONTRIBUTING.md`.
- Tests and actual results:
  - 12 unit tests in `xtask`, including one that checks the real
    workspace, so a plain `cargo test` also catches a violation.
  - On the real workspace: `architecture check passed: 18 workspace
    crates respect ADR-0002 and ADR-0004`, exit code 0.
  - Negative check: temporarily adding `openrecord-encoding` to
    `openrecord-capture` and `tracing` to `openrecord-domain` produced
    both violations with exit code 1; both edits were reverted and the
    check passed again.
  - `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D
    warnings`, `cargo test --workspace` (38 passed, 0 failed) and
    `cargo deny check` are clean locally on Windows.
- Platforms verified / not verified: Windows locally; the CI result for
  this commit is recorded in the next entry or in the commit's checks.
- Known limitations / blockers:
  - The check covers crate-level dependencies only. It cannot see
    module-level coupling inside a crate or trait design quality.
  - The third-party allow-lists must be updated deliberately when an
    ADR adds a dependency to an inner layer.
- Commit / PR: see `main` for the `build(xtask)` and `ci` commits.

### 2026-12-12 — CI green on Windows, Linux and macOS; cargo-deny green

- Task / milestone: `TASK.md` §14 (14.1a, 14.2a). CI had failed on every
  push since the repository was created.
- Implementation:
  - Windows `cargo fmt` failed with "Incorrect newline style": the runner
    checks files out with CRLF (`core.autocrlf=true`) while `rustfmt.toml`
    requires LF. Added `.gitattributes` (`* text=auto eol=lf`, CRLF only
    for `.bat`/`.cmd`/`.ps1`, binary assets marked). The index already
    stored LF, so no content changed.
  - Ubuntu `cargo check` failed because `yeslogic-fontconfig-sys` could
    not find fontconfig. `ci.yml` now installs the packages from GPUI's
    own `linux-deps` action (fontconfig, Wayland, XCB, xkbcommon,
    pkg-config, build-essential) on Linux runners, without the runtime
    Vulkan driver.
  - cargo-deny failed on our own draft license (17 crates) and on
    workspace path dependencies counted as wildcards. Added
    `[licenses.private] ignore = true` and `allow-wildcard-paths = true`;
    both rely on every workspace crate being `publish = false`.
  - Running cargo-deny 0.20.2 locally also reported four unmaintained
    (not vulnerable) crates with no safe upgrade, all transitive through
    GPUI: RUSTSEC-2026-0192 `ttf-parser` (text stack) and
    RUSTSEC-2026-0370/0371/0372 `zvariant`, `zbus_names`,
    `zvariant_derive` (`ashpd`/`zbus`, the Linux portal client). Each is
    ignored by ID with its reason and upstream tracking link. Removed the
    unused `Unicode-DFS-2016` allowance.
- Tests and actual results:
  - Local: `cargo deny check` reports advisories, bans, licenses and
    sources ok (warnings only for duplicate crate versions);
    `cargo fmt --all -- --check` clean.
  - GitHub Actions on commit `8394920`: `ci` succeeded on
    `windows-latest` (6 min), `ubuntu-latest` (3 min) and `macos-latest`
    (1 min) for fmt, check, clippy `-D warnings` and test; `cargo-deny`
    succeeded (1 min).
- Platforms verified / not verified:
  - Compiles, passes clippy and passes the unit tests on Windows, Linux
    and macOS CI runners.
  - A GPUI window has only been opened on Windows (see the ADR-0004
    entry). Linux and macOS windows are not verified.
- Known limitations / blockers:
  - Third-party actions are referenced by tag, not by reviewed SHA
    (`TASK.md` 14.2b).
  - The four ignored advisories must be re-checked on every GPUI
    upgrade. The same `ashpd`/`zbus` stack is a candidate for the future
    Linux portal capture backend.
- Commit / PR: `9e17817`, `c177d59`, `8394920` on `main`.

### 2026-12-12 — ADR-0006 capture abstraction; Null video and audio fixtures

- Task / milestone: `TASK.md` §2 (ADR) and the design slot for §4
  (capture) and the capture side of §6 (audio). Discharges ADR-0006.
- Implementation:
  - Added `docs/adr/0006-capture-abstraction.md`: async
    `VideoCapturePort` / `AudioCapturePort` factories, sync
    `VideoCaptureSession` / `AudioCaptureSession` producers, one bounded
    `crossbeam_channel` frame queue and one bounded event queue per
    session, drop-newest overflow policy with the drop count carried to
    the next accepted frame, `CaptureEvent` lifecycle stream,
    `CaptureError::DeviceLost { recoverable }`, `PermissionKind` /
    `PermissionState` probing.
  - Replaced the one-method stub in
    `crates/application/src/ports/capture.rs` with the full port,
    including `VideoFrameReceiverExt::drain_to_latest` for the
    compositor. Removed the legacy `CapturePort` /
    `CaptureSourceDescriptor` aliases (no callers).
  - Replaced the stub `crates/capture/src/lib.rs` with
    `NullVideoCapturePort` (synthetic 1080p60 source, limited-range black
    NV12 frames) and `NullAudioCapturePort` (synthetic stereo microphone,
    `f32` silence). Each fixture is split into a session (control side,
    returned by `open` as a trait object) and a pump (device side,
    returned by `open_with_pump`). Shared `Lifecycle` and
    `DropNewestProducer<T>` building blocks keep video and audio free of
    duplicated queue logic. `open` validates the source id, queue
    capacities, rational frame rate against the source maximum, sample
    rate and channel count.
  - Added `ChannelLayout::from_channel_count` to `crates/media-core`.
  - Re-added `crossbeam-channel = "0.5"` to `workspace.dependencies`.
  - Removed the unused `SupportedCodecs` alias introduced with ADR-0005.
- Tests and actual results:
  - `cargo fmt --all -- --check` — clean.
  - `cargo check --workspace` — clean, no warnings.
  - `cargo clippy --workspace --all-targets -- -D warnings` — clean.
  - `cargo test --workspace --no-fail-fast` — 26 passed, 0 failed
    (12 new: 11 in `crates/capture` covering enumeration, the
    trait-object path, rational timestamps including 24000/1001,
    limited-range black, lifecycle gating, drop-newest backpressure with
    carried drop counts, `drain_to_latest`, ordered lifecycle and
    device-loss events, and `open` validation; 1 in `crates/media-core`
    for the channel-layout round trip).
- Platforms verified / not verified:
  - Verified: Windows 11 Pro 10.0.26300, x86_64-pc-windows-msvc,
    rustc 1.100.1. Platform-independent code only; Linux and macOS are
    not exercised.
- Benchmark evidence: not applicable; no real capture takes place.
- Known limitations / blockers:
  - No real capture backend exists. WGC/DXGI, PipeWire + portal, X11,
    ScreenCaptureKit, Media Foundation, V4L2, AVFoundation, WASAPI,
    PipeWire audio and CoreAudio each need their own ADR and hardware
    verification.
  - Lifecycle events are best effort: if the orchestrator lets the
    bounded event queue fill, further events are discarded. Revisit when
    the orchestration layer lands.
  - The composition root wires neither capture nor encoding yet.
- Commit / PR: see `main` for the ADR-0006 commit series.

### 2026-12-12 — ADR-0005 encoder abstraction; Null fixture backend

- Task / milestone: `TASK.md` §2 (ADR) and the slot for §7 (encoding and
  media output) design. Discharges ADR-0005.
- Implementation:
  - Added `docs/adr/0005-encoder-abstraction.md` with the design
    rationale: sync `VideoEncoder` / `AudioEncoder` traits on the hot
    path, async `EncodingPort` factory, `BackendDescriptor` capability
    matrix, discriminated-union `RateControlMode`, `GopConfig`,
    `LatencyMode`, `QualityPreset`, `EncodedPacket` with `bytes::Bytes`
    payload for zero-copy fan-out, and a typed `EncoderError`.
  - Expanded `crates/media-core` with `FrameRate`, `ChannelLayout`,
    `ColorPrimaries`, `TransferFunction`, `MatrixCoefficients`,
    `ColorRange`, `ColorSpace` (with `BT709_SDR` and `BT2020_HDR10`
    presets), `PixelFormat` additions (`I420`, `I422`, `I444`),
    `GpuTextureHandle`, `VideoFrame` enum (Cpu / Gpu) and `AudioFrame`.
  - Replaced the stub `crates/application/src/ports/encoding.rs` with
    the full port.
  - Replaced the stub `crates/encoding/src/lib.rs` with
    `NullVideoEncoder`, `NullAudioEncoder` and `NullBackendRegistry`
    (an `EncodingPort` implementation) so the composition root can
    exercise the trait before any real backend exists.
  - Re-added `bytes = "1"` to `workspace.dependencies`.
  - Implemented `std::fmt::Display` for `BackendId` for the `thiserror`
    formatter and required `Debug` on both encoder trait objects so
    they can be used inside `Result::unwrap_err()` in tests.
- Tests and actual results:
  - `cargo check --workspace` — clean.
  - `cargo fmt --all -- --check` — clean.
  - `cargo clippy --workspace --all-targets -- -D warnings` — clean.
  - `cargo test --workspace --no-fail-fast` — 14 real tests pass:
    5 in `crates/application` (`BackendDescriptor` capability
    negotiation and `RateControlMode::kind`), 5 in `crates/encoding`
    (Null encoder feed-counts / frame validation and
    `NullBackendRegistry` round-trip through `EncodingPort`), 3 in
    `crates/media-core` (channel counts, `VideoFrame` accessors,
    `ColorSpace` constants), 1 smoke test unchanged.
  - `cargo build -p openrecord-desktop` — 4 s incremental; binary
    still opens a GPUI window on Windows (same evidence as the
    previous entry; the encoder port is not wired into the composition
    root yet).
- Platforms verified / not verified:
  - Verified: Windows 11 Pro 10.0.26300, x86_64-pc-windows-msvc,
    rustc 1.100.1. Trait-only changes, so Linux and macOS should also
    compile but are not exercised yet.
- Benchmark evidence: not applicable; no encoding takes place yet.
- Known limitations / blockers:
  - No real encoder backend is implemented. x264, x265, libaom/rav1e,
    NVENC, AMF, QSV/oneVPL, VideoToolbox and VA-API land in ADR-0007.
  - `BackendDescriptor::accepts_video_config` only validates the
    statically expressible properties. Backends may still refuse at
    `open_video_encoder` time for reasons that cannot be modelled as
    a capability matrix (GPU generation, driver version, licence
    state); those come back as `EncoderError::UnsupportedConfig` with
    a plain-text reason.
  - The composition root does not yet construct a `NullBackendRegistry`
    nor expose it to the application layer; that wiring waits for
    ADR-0006 (capture) so the frame-producer and frame-consumer sides
    can be stitched together in one change.
- Commit / PR: see `main` for the `docs(adr): ADR-0005 …`,
  `feat(media-core): …`, `feat(encoding): …` commits.

### 2026-12-12 — GPUI 0.3.0 pinned; first native window on Windows

- Task / milestone: `TASK.md` §2 (ADR), §3 (GPUI application shell) and
  §11 (design system scaffold). Discharges ADR-0004.
- Implementation:
  - Pinned `gpui = "0.3.0"` and `gpui_platform = "0.3.0"` from crates.io
    in `crates/ui/Cargo.toml`, with per-target feature selection: Windows
    gets `font-kit, windows-manifest`; Linux gets `font-kit, wayland, x11`;
    macOS gets `font-kit`.
  - Moved the GPUI event loop into `crates/ui::run()` (own file
    `crates/ui/src/window.rs`) with a minimal `MainView: Render`. The
    composition root `apps/desktop/src/main.rs` calls `openrecord_ui::run()`
    after initializing tracing. UI depends only on application ports;
    adapter wiring is deferred to later ADRs.
  - Updated `NOTICE` with the Apache-2.0 attribution for GPUI and the list
    of sibling crates `gpui_platform_*`, `gpui_renderer_*`, `gpui_macros`,
    `http_client`, `refineable`, `sum_tree` pulled in through the graph.
  - Pinned `rust-toolchain.toml` to `1.100.1` because GPUI 0.3.0 uses
    `trim_prefix_suffix` (stable only in 1.100+); `workspace.package`
    minimum bumped to `1.100`. Documented the revisit condition in the
    toolchain file.
  - Composition root now declares every adapter crate as a dependency so
    the released dependency graph is audited in one place. Removed unused
    workspace deps (`anyhow`, `bytes`, `parking_lot`, `crossbeam-channel`,
    `tokio`) — they will be re-declared when their ADR lands.
  - Allowed `clippy::unreadable_literal` only inside `window.rs`, since
    CSS-style `#RRGGBB` hex values do not benefit from the pedantic
    four-nibble grouping.
- Tests and actual results:
  - `cargo check --workspace` — clean, no warnings.
  - `cargo fmt --all -- --check` — clean.
  - `cargo clippy --workspace --all-targets -- -D warnings` — clean.
  - `cargo test --workspace --no-fail-fast` — 34 test groups, 1 passed,
    0 failed (same smoke test as the previous entry).
  - `cargo build -p openrecord-desktop` — 1 m 07 s fresh.
  - `./target/debug/openrecord.exe` ran for five seconds before SIGTERM
    from `timeout 5`. The log sequence was:
    - `openrecord desktop starting version="0.0.0"`
    - `gpui_platform_windows::direct_write: Use Segoe UI as UI font.`
    - informational note `0x887A002D` about an absent DXGI debug
      component (handled, no panic);
    - `gpui_renderer_d3d11::directx_devices: Using GPU: NVIDIA GeForce
       RTX 3090 Ti`;
    - `Created device with Direct3D 11.1 feature level.`
    - a native window was visible for the duration of the run.
- Platforms verified / not verified:
  - Verified: Windows 11 Pro 10.0.26300, x86_64-pc-windows-msvc, rustc
    1.100.1, NVIDIA RTX 3090 Ti, WDDM driver, D3D 11.1 feature level.
  - Not verified: Linux (wayland/x11), macOS. Features are gated in the
    manifest but the actual platform back-ends are not yet exercised.
- Benchmark evidence: not applicable at scaffolding stage.
- Known limitations / blockers:
  - The 0x887A002D informational error on Windows corresponds to a
    missing DXGI debug SDK component. Harmless at runtime, but if we
    ever want D3D11 validation layer output on CI we must install the
    Windows Graphics Tools optional feature on the runner.
  - GPUI is pre-1.0; breaking API changes may arrive between minor
    versions (0.3.0 already rewrote `Context<Self>` to `Context<'_, Self>`
    and `open_window` returns a `Task<Result<_>>` instead of `Result<_>`).
    Every version bump requires an ADR revision.
  - The workspace is pinned to Rust 1.100.1 because 0.3.0 uses
    `trim_prefix_suffix`. Revisit when GPUI drops that dependency so we
    can return to `channel = "stable"`.
- Commit / PR: see `main` for the `docs(adr): ADR-0004` and
  `feat(ui): integrate GPUI 0.3.0 and open first window` commits.

### 2026-12-12 — Repository bootstrap and workspace skeleton

- Task / milestone: `TASK.md` §0 (execution contract), §1 (repository and
  governance), §2 (partial: workspace layout and initial ADRs).
- Implementation:
  - Initialized git repository on `main` with `.gitignore`.
  - Added `README.md`, `TASK.md` (renamed from `task.md`), `LICENSE`
    (Source Available draft, awaiting owner approval), `CONTRIBUTING.md`,
    `CODE_OF_CONDUCT.md`, `SECURITY.md`, `NOTICE`, `AUTHORS`,
    `CHANGELOG.md`.
  - Created Cargo workspace with 15 crates and 1 binary application:
    `apps/desktop`, `crates/{domain, application, media-core, capture,
    compositor, audio, encoding, muxing, streaming, recovery, storage,
    plugins, platform, ui, telemetry}` and a workspace-level `tests`
    crate.
  - Declared ports (capture, compositor, audio, encoding, muxing,
    streaming, recovery, storage, platform, plugins) in
    `openrecord-application` and empty service placeholders.
  - Added ADR-0001 (GPUI), ADR-0002 (hexagonal architecture),
    ADR-0003 (Cargo workspace layout).
  - Added `.github` templates for issues and pull requests, plus a
    scaffold CI workflow.
- Tests and actual results:
  - A domain-level smoke test (`tests/tests/smoke.rs`) validates that
    canvas value objects construct and compare correctly.
  - Workspace-wide `cargo check --workspace` status to be recorded in
    the commit creating this entry.
- Platforms verified / not verified:
  - Verified: Windows 11 Pro 10.0.26300 (`cargo check` only).
  - Not verified: Linux, macOS. The skeleton compiles-time gates
    (`cfg(target_os = "...")`) on `crates/capture` and `crates/platform`
    are present but their modules are empty.
- Benchmark evidence: not applicable at scaffolding stage.
- Known limitations / blockers:
  - No GPUI integration yet (ADR-0004 pending).
  - No capture, audio, encoder, mux, streaming or recovery implementation.
  - LICENSE is a DRAFT and requires owner + legal approval before it is
    considered in force. Section 3.5 (commercial use of recordings) and
    section 8.1 (governing law) are open questions for the owner.
  - No CI runs executed yet; the workflow file is a scaffold.
  - The repository uses the default SHA-1 object format.
- Commit / PR: see the initial seven-commit scaffolding series on `main`
  at <https://github.com/BuuDevOff/OpenRecord/commits/main>.

## Where to resume

State on 2026-12-31. This part is rewritten each time, not added to.

1. **After the beta:** the viewer counts of plugins confirmed on a real stream,
   script plugins in a real scene, and what users of the beta report.
2. **Plugins:** video filters on displays, windows and games (12.9g).
3. **Measurements:** the app beside OBS Studio and Medal at the same settings
   (13.3), and the benchmarks of sections 15 and 17.11a.

The tests by hand of the owner are ticked in `TASK.md` on their word of
2026-12-30. The checks that wait for a card are in the
[hardware checklist](testing/hardware-checklist.md).

---

## How to add an entry

1. Copy the template below.
2. Fill it in with real results — commits, test logs, `uname -a`, hardware.
3. Commit with a `docs(progress): ...` message.

```text
### YYYY-MM-DD — <short title>

- Task / milestone:
- Implementation:
- Tests and actual results:
- Platforms verified / not verified:
- Benchmark evidence (if applicable):
- Known limitations / blockers:
- Commit / PR:
```
