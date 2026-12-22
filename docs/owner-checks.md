# Checks for the owner

What the development sessions cannot check themselves: they open no
app window, install nothing on this machine, and run the GPU tests only
when the NVENC encoder is idle. Each line says what to do and what
should happen. The entry of `docs/progress.md` named in brackets has
the details and the tests already run. Tick a line here, or tell the
session, once it is done; a failure goes in an issue or the next
session's message.

## Record, Pause and Go Live

- [ ] Record with NVENC, press Pause, then Resume, then Stop. The file
  plays with the paused span left out, and the time under Record stops
  during the pause. ("One encoder for Record and Go Live: pause and the
  app")
- [ ] Go Live while recording, on a test destination. The recording
  keeps going, and the stream starts at the stream's bitrate. Then stop
  the stream: the recording goes on. ("One encoder for Record and Go
  Live: the rate switch")
- [ ] Press Stop just after Record. The window does not freeze. If the
  start is still running, Stop says a recording is already starting,
  and a second press stops it. ("A Stop during a Record start answers
  busy at once")

## Disk space

- [ ] Settings > Recording > Disk space: type "abc", then "0", then 5
  and 5. Each shows its message under its field. Set 20 and 5, save,
  restart Open Record: 20 and 5 are kept. ("The disk space levels of
  Record are settings")
- [ ] Record to a disk with less free space than the stop level. Record
  refuses and says to free space, choose another folder or lower the
  stop level. ("The disk space levels of Record are settings")
- [ ] Record to a disk that fills up while recording. "Disk space is
  low" shows under Record, then the recording stops on its own and the
  file plays. ("Free space under the Record control")

## Scenes in Record and Go Live (merged without the NVENC hardware run)

- [ ] With no scene, or an empty active scene, Record with NVENC: the
  file shows the primary display, as before.
- [ ] Add the display and a colour to the active scene and Record. The
  file shows the scene from its first frame, at 30 frames a second.
- [ ] Add a window that is not open to the active scene, with nothing
  else, and Record. The file is black, and the line under Record says
  no source of the scene is drawn.
- [ ] Go Live while recording a scene: the stream shows the same scene.
  The preview beside the recording keeps working.

## Destinations

- [ ] Settings > Destinations: add an SRT destination with a
  passphrase. Edit it and leave the passphrase field empty: the
  passphrase is kept. Then press Remove passphrase and save. Reopen it:
  no passphrase is saved. ("A saved SRT passphrase can be removed from
  the form", "SRT passphrase field in Settings > Destinations")

## Sources

- [ ] A window source's menu lists the open windows by title and marks
  the one in use. Pick one and check the cursor switch. ("The FFmpeg
  7.1 fold and the window picker")
- [ ] A 7.1 source sounds right folded to 5.1: back channels at the
  same level, sides a little lower. ("The FFmpeg 7.1 fold and the
  window picker")

## Round 2 of the workflows: on screen

Each line below comes from the entry "Round 2 of the workflows: capture
and GPU, media output, audio; main gets everything".

- [ ] Production with studio mode on: the row above the preview shows
  the switch, the canvas choice, each canvas's Preview and Program, Swap
  and Transition, and Ctrl+Shift+S, T, X and K work. The stage preview
  shows the Preview; since the first cross-section round the Program
  view shows beside it, and with NVENC recordings and streams show the
  PC Program.
- [ ] Channels panel with one destination throttled: "Congested · ... ·
  N dropped" and the amber dot read well at the narrowest rail, and the
  Go Live summary turns amber.
- [ ] Recovery report with a recording that cannot be recovered:
  "Dismiss…" asks first with "Keep listed" focused, and the recording is
  not listed at the next start. A recording with a shorter confirmed
  part offers "Copy the confirmed part".
- [ ] Settings > Audio > Routing matrix with many sources and tracks, at
  100 and 150 % scale: track names in the 60 px headers, the glyphs and
  wheel scrolling.
- [ ] The mixer's meters with a real device: the faded peak behind the
  solid RMS and the hold mark read well, and a meter whose input stops
  drops to the bottom after half a second with its clip light kept.

## Round 2 of the workflows: hardware

From the same entry ("Round 2 of the workflows: capture and GPU, media
output, audio; main gets everything").

- [ ] On the RTX 3090 Ti, run `d3d11_scene_filters`,
  `d3d11_preview_blend` and `d3d11_blend` (in `openrecord-compositor`):
  each passes against the CPU reference.
- [ ] Run `cargo test -p openrecord-gpu --test d3d11_bridge` with two
  devices on the RTX 3090 Ti: frames pass through the shared texture
  with no CPU transfer.
- [ ] A bridge between the AMD iGPU and the NVIDIA GPU falls back to the
  counted CPU copy.
- [ ] Read `WgcStats::transfers()` during `wgc_gpu_live` at 3440x1440:
  one GPU copy per frame and no readback.
- [ ] Capture a window that sets `WDA_MONITOR` and one that sets
  `WDA_EXCLUDEFROMCAPTURE`, and a DRM video: the recording shows black,
  or leaves the window out. Later, on macOS and Linux, the Screen
  Recording prompt and the ScreenCast portal picker appear.
- [ ] Run `cargo test -p openrecord-audio-devices --test
  wasapi_details_live -- --ignored` on real endpoints (it starts no
  stream). Note the buffer ranges reported, whether a USB headset's
  speakers and microphone share a container id while onboard endpoints
  share the computer's, and whether reading the range turns on the
  microphone indicator.
- [ ] Applications that play sound are listed by program with real
  sessions (`applications()`), once something in the app calls it.
- [ ] The replay buffer fed by a real NVENC session, once the app
  attaches one: a save gives a file that starts on a keyframe and plays.
- [ ] NVENC H.264 or HEVC recorded into MKV through the app, once the
  program recorder supports the container choice.

## Rounds 3 and 4 of the workflows: on screen

Each line below comes from the entry "Rounds 3 and 4 of the workflows:
wiring into the app".

- [ ] Settings > General > Language: pick Français. Settings > Recording
  reads in French at once; restart and the choice is back to
  System. On a Windows set to French, the app starts in French.
- [ ] Settings > Audio: turn one track's Record switch off and change
  another's bitrate, then record. The file has the tracks and bitrates
  chosen. Switch Simple and Advanced: nothing in the routing changes.
- [ ] A clear window (0 % opacity, no blur) over a white and then a
  black desktop, in both themes: panels and their text stay readable. A
  switch that is on and a slider's fill show their outline.
- [ ] On the PC canvas: the rotation knob of a selected source, also one
  at the canvas top or fitted to the canvas; the safe areas over a
  picture; the Canvas actions menu at the pointer; Shift+Ctrl+H, Ctrl+L,
  Ctrl+F and Ctrl+R; the crosshair over the knob and resize arrows over
  the handles, at 100 and 150 %.
- [ ] Settings > Destinations > Add destination at 960 x 600, at 100
  and 150 %: the platform filter wraps onto a second row and the
  thumb sits on the chosen option.
- [ ] A mixer strip at 1080p and in the smallest window: trim and pan
  may overlap the mute, solo and clip buttons by a few pixels (found by
  a test).
- [ ] First start with an existing `scenes.json`: the scenes show as a
  collection, `scene-collections` holds a copy and `scenes.json` is left
  as it was. Then the collection button: new, rename, switch, and import
  and export through the system dialogs.
- [ ] Add a Text source, choose Edit text… and type `Live\nnow`, then
  step Alignment, Larger text and Outline: the preview shows two
  centred, outlined lines. In the smallest window, Rename and Remove
  stay reachable in its menu.
- [ ] A slideshow of a few image files: the fade and the shuffle look
  right in the preview.
- [ ] Settings > Video > Canvases, Settings > Recording > Output and File
  splitting, and the Stream section of a destination in
  Settings > Destinations: readable, every control reachable by Tab.
- [ ] After a recording, press Replay and Screenshot: each file lands in
  the recordings folder and the status line names it. Open the Library
  (Ctrl+Shift+L): Convert to MP4 and Delete on a real recording.
- [ ] Close the app while a recording runs with Convert finished
  recordings set to Classic MP4: no empty `.remuxed.mp4` or `.partial`
  file is left beside the recording.
- [ ] Go Live with one channel that stalls: the summary beside Go Live
  and the channel row read as congested.
- [ ] The mixer dock in Advanced mode: the Patchbay tab, links lit by
  sound, a right click on a node, a link and the background, Shift+F10
  on a selected node. In Simple mode the dock shows the strips only.
- [ ] Each input strip's Mon button: the menu opens by keyboard and
  pointer, and a mode that would feed back is disabled with its reason.

## Rounds 3 and 4 of the workflows: hardware

From the same entry ("Rounds 3 and 4 of the workflows: wiring into the
app").

- [ ] On the NVIDIA machine, Record into MKV with AAC tracks: the file
  plays with every track. Choose WebM: Record refuses by name.
- [ ] `cargo test -p openrecord-desktop --release -- --ignored
  --nocapture --test-threads=1 program_live`: it prints the frames lost
  and the stream guard's report, and passes.
- [ ] A disk that fills up during a recording with the software encoder:
  the recording stops, its file plays to the end, and the 256 MiB
  reserve file is gone.
- [ ] On a Windows build without Windows Graphics Capture, the preview
  captures the display through Desktop Duplication with the pointer
  drawn in (I-beam, colour arrow, text cursor).
- [ ] On the RTX 3090 Ti, `d3d11_stinger` and `d3d11_preview_effects`
  (in `openrecord-compositor`) pass against the CPU reference.
- [ ] Remux a real NVENC H.264 and AAC MKV recording to classic MP4 and
  open it in a player.
- [ ] `OPENRECORD_KEEP_MEDIA=1 cargo test -q -p openrecord-muxing --test
  multitrack_layouts -- --nocapture`, then section 5 of
  `docs/architecture/multitrack-compatibility.md` in DaVinci Resolve,
  Premiere Pro and VLC, filling its results table (6.1t).
- [ ] With a real camera or capture card and a microphone, record a
  clap, set the microphone's sync offset (in `audio-routing.json`, no
  control yet) until sound and picture line up, and check a long
  recording stays aligned.
- [ ] A WAV file set as a media file input in `audio-routing.json`
  (`"kind": {"type": "media_file", "path": "...", "looping": true}`) is
  heard in the running app.
- [ ] The audio track benchmarks of `docs/benchmarks/audio-tracks.md` on
  an idle machine with real devices and the mixer in MMCSS Pro Audio.
- [ ] Wired since rounds 5 and 6 and the first cross-section round: the
  System section of Settings > Advanced on this machine (Windows 11,
  Direct3D 11_1, WGC and duplication, NVENC API 13.x, no notices);
  ADR-0164's webcam plan, as far as the device menu goes (no camera is
  opened yet); the virtual camera in the Camera app or Teams at each
  size, at 30 and 60 fps; a recording split by one minute and by size
  with NVENC; NVENC at canvas sizes such as ultrawide, 4:5 and 8K.
- [ ] Once the app wires it: a projector on a second display (edges, 100
  and 150 %, Escape and Alt+F4, an unplug).

## Rounds 5 and 6 and the first cross-section round: on screen

Each line below comes from the entry "Rounds 5 and 6 of the workflows
and the first cross-section round".

- [ ] Turn a Windows contrast theme on and off (in Windows Settings,
  Accessibility, Contrast themes) while Open Record is open: when its
  window comes back to the front, the palette turns opaque and unlit,
  then back.
- [ ] Settings > Appearance > Display at 80 and 150 %: every page fits
  and reads well. The preview canvases are not yet placed right away
  from 100 % (the stage fix is not committed); note what you see. Turn
  Windows animation effects off with Motion on System: switches and
  entrances jump to their end. Restart: the preview quality is kept.
- [ ] Choose Français: the Settings pages, "Lancer le direct" /
  "Arrêter le direct", the stream summary, the routing matrix, the
  mixer strips and the patchbay read naturally and fit, among them
  "Baie de brassage" and "Ret+" on a strip.
- [ ] Settings > Hotkeys: change a Production shortcut, also to one
  with Shift and a digit and to one with Ctrl+Alt on a French keyboard;
  the new keys work, the old ones do nothing, and a taken key is refused
  with its holder's name.
- [ ] While recording, the transport bar shows the free space; the
  readout's amber and red lines and each figure's tooltip read well at
  1200 px and at the narrowest window.
- [ ] The mixer at 100 and 150 %, also at the smallest dock height: each
  strip's send lines (Pre/Post, level, mute) and its "N aux" line with
  the monitor dot; the name button's menu (Rename…, the seven colours);
  a strip shows its sends twice, the count and the lines: keep both or
  one.
- [ ] Settings > Audio: the track rows with the layout choice, bitrate
  and Record switch; a 7.1 track says a recording cannot start. The
  routing matrix footer: M and the Mute button, a monitoring bus feeding
  a track named under the grid. The patchbay: the Arrange section with
  two and three boxes selected, and P on a link.
- [ ] Settings > Recording > Canvases and tracks: pick two tracks and
  record; the file holds those two. Mobile and Both are refused with a
  sentence. A file name with `{scene}` carries the scene on air.
- [ ] Studio mode: the Program view beside the Preview, a fade and a
  wipe mixed in it, and one display shown in both views.
- [ ] The source tree: close a captured window and check the row's
  icon, tooltip and menu; Reconnect is greyed out in this build.
- [ ] The Library: Export stems on a recording with sound, the progress
  and Cancel, and the message naming the folder.
- [ ] Settings > Destinations: the Title section of a Twitch, YouTube and
  Kick destination; it says the title is not sent yet.

## Rounds 5 and 6 and the first cross-section round: hardware and devices

From the same entry.

- [ ] On the NVIDIA machine, with studio mode on: Record and Go Live
  show the PC Program, and a Transition changes what they show (as a cut
  for fades and wipes).
- [ ] On the NVIDIA machine: a scene with a Screen layer and a colour
  correction on a display capture is recorded filtered; a canvas set of
  1080x1920 at 60 fps; a split recording on NVENC; a disk that fills up
  during an NVENC recording stops it with the file whole; the startup
  log line of the encoder probe.
- [ ] A window source after the captured program restarts: it is found
  again by its program and title.
- [ ] On a machine without NVENC, a stream profile left automatic still
  saves in Settings > Destinations.
- [ ] `cargo test -p openrecord-audio-devices --test wasapi_streams_live
  -- --ignored` (it turns on the microphone indicator) and `--test
  wasapi_render_live -- --ignored` (500 ms of silence on the default
  playback device, 0 underruns). Note which Windows 10 builds below
  20348 offer process loopback.
- [ ] Once the app opens the monitor output: listen to the Monitor bus
  on headphones over a long session for drift skips.
- [ ] With real devices: two paths of different latency summed on a bus
  with no comb filtering, and ducking through a sidechain, by ear.
- [ ] Stems of real recordings (a six-track AAC fragmented MP4, a PCM or
  FLAC Matroska) in a DAW, lined up with the video; 5.1 AAC channel
  order by ear.
- [ ] A Go Live to Twitch with a VOD track: Twitch takes it as the
  second audio track over RTMP and RTMPS.
- [ ] `cargo test -p openrecord-compositor --test
  d3d11_preview_transitions` and `--test kept_filter_copies` on the RTX
  3090 Ti.
- [ ] `OPENRECORD_SOAK_MINUTES=30 cargo test --release -p
  openrecord-streaming --test soak -- --ignored --nocapture
  recording_and_streaming_stay_bounded_for_minutes` on a quiet machine.
- [ ] Linux and macOS: the first CI run on `main` of `soak`, `upgrade`,
  `open_handles_follow_files_opened_and_closed` and `process_plugin`;
  high contrast and motion are not read there yet.
- [ ] Once wired: the display picker on several monitors (the
  arrangement, the still picture, an area snapped to even pixels); an
  H.264 or HEVC MP4 and an MKV as video file sources; Reconnect and a
  window that sets `WDA_MONITOR` or `WDA_EXCLUDEFROMCAPTURE` saying
  Protected or Excluded.

## Cross-section rounds 7 to 11 and the review: do these first

These follow defects that the tests over fakes had not shown. Each fix
has its own test, but none was tried on the real hardware.

- [ ] Record your screen for ten seconds with NVENC, then a window, and
  play both files. The picture is there. Until `6c3a8b7b` displays and
  windows were missing from Record, Go Live with NVENC and the virtual
  camera, while the preview showed them.
- [ ] Record a screen that does not move, with 5 B-frames chosen on
  Settings > Output, for a minute. The recording goes on. (`1c09d891`)
- [ ] After a graphics driver update, or Win+Ctrl+Shift+B, press Record
  again without restarting Open Record. It records. (`22e08fcf`)
- [ ] Save a replay and close the window at once. The app waits, and the
  replay is whole. (`20d0f578`)
- [ ] Close the window while recording and streaming to a test
  destination. The file is whole and the log lists each exit step.
  (ADR-0265)
- [ ] Start `openrecord --safe-mode` once. A strip above the tabs says
  so, and the saved scenes come back at the next normal start.
- [ ] Transform editor (Ctrl+E on an item, ADR-0272): type values, use
  Tab and the arrow keys, then drag several selected items. Look at it at
  100 % and 150 % interface scale.
- [ ] Turn on monitoring for one input, with headphones. It is heard, and
  no feedback starts when the device is changed. (ADR-0254)
- [ ] Settings > Advanced: export the settings, import them, then reset,
  restarting after each. The replaced files are kept beside the new ones,
  and after a reset the stream keys are gone from Credential Manager.
  (ADR-0159)

With a device or an account:

- [ ] A webcam and a capture card:
  `cargo test -p openrecord-capture --test mf_video_device_capture_live -- --ignored --nocapture`,
  then as a source in a scene; unplug it and plug it back. (ADR-0271)
- [ ] The Recycle Bin, on a file made for it, on the system drive, a USB
  drive and a network share:
  `OPENRECORD_RECYCLE_CHECK=<file> cargo test -p openrecord-platform --lib live_recycle_of_a_file_named_by_hand -- --ignored --nocapture`.
  Only the first goes to the bin; the others are refused and kept.
  (ADR-0241)
- [ ] Platform sign-in: register Open Record with Twitch or YouTube, fill
  `oauth-providers.json` (`docs/accounts/oauth.md`), then Connect,
  Refresh and Disconnect a test destination. (ADR-0253)
- [ ] The benchmarks, on an idle machine: the commands `bench list`
  prints, then the OBS protocol of `docs/benchmarks.md`. (ADR-0281)

Decisions these rounds ask for:

- [ ] Ctrl+Shift+N opens the notifications (ADR-0206) and also lowers the
  Instant Delay (ADR-0236); in Production the delay wins. Suggested: other
  default keys for the delay, so a slip never weakens the protection.
- [ ] One instance of Open Record at a time? Today several can run, share
  the same settings files, and a third start within 30 seconds opens in
  safe mode. Suggested: a second start brings the open window forward.
  (ADR-0219)
- [ ] Which destinations Competitive Protection covers by default.
  Proposed: every platform of the catalog, self-hosted ones included; only
  the custom server is exempt, and each destination can be changed.
  (ADR-0235)
- [ ] The installer's Start menu shortcut must carry the application id
  `BuuDevOff.OpenRecord`, or Windows refuses the toasts; the call that
  adopts the id at start ships in the same release. (ADR-0247)
- [ ] When the capture or the encoder fails while live, the stream ends
  and says why. Should it restart by itself?
- [ ] When the sound cannot start, only Record says so. Should the Live
  screen say it too?
- [ ] The alpha, beta and stable gates proposed in
  `docs/progress/release-review.md`.

## Install and virtual camera

- [ ] The Windows setup of the last release installs, starts and
  uninstalls. ("The release files of `c413ad0`")
- [ ] The virtual camera, as in ADR-0033's "Owner's test plan": the
  permission prompt and a declined prompt, the camera listed under its
  name in another application, a rename while it runs, a second
  account.

## Decisions only the owner takes

- ADR acceptance: 47 ADRs are Proposed, from the media pipeline
  (ADR-0060 to ADR-0065) to the one-encoder design (ADR-0090).
- Branch protection on `main` (`TASK.md` 1.7b), the final licence
  (1.5a), and the licensing decisions of 2.4c.
- ADR acceptance, round 2: round 2 proposed 14 ADRs.
  - ADR-0121 Replay buffer of encoded packets, with three questions: the
    stream's audio or the recorded tracks, a replay that keeps the
    pipeline running on its own, a fixed 64 MiB cap or one that follows
    the bitrate.
  - ADR-0122 Screenshots, the recording library and remuxing to classic
    MP4.
  - ADR-0123 Recording container choice.
  - ADR-0124 Encoder profiles and shared encoded packets.
  - ADR-0126 Dismissing unrecoverable recordings: the `.ordismissed`
    marker is the new on-disk format ADR-0031 asked the owner to
    approve.
  - ADR-0127 Blend modes and source filters in scenes (scenes file
    format 2).
  - ADR-0128 Transfer counters per device and a bridge between two
    devices: one bounded exception to ADR-0017 (a context lock held
    while waiting for the keyed mutex).
  - ADR-0129 Several scene collections and switching between them: it
    brings collection switching back into V1, which ADR-0026 had left
    out.
  - ADR-0130 Canvas set, shared captures and idle canvases.
  - ADR-0132 Live pacing counters, protected content and capture
    consent.
  - ADR-0135 Node editor model in the domain, patchbay view in GPUI.
  - ADR-0136 Separate output mixes and audio per destination.
  - ADR-0137 WASAPI endpoint details and application audio sessions.
  - ADR-0138 Track layouts in recordings.
  - Amended, still Proposed: ADR-0078 (studio mode: program tracks and
    controls) and ADR-0109 (the mixer strips draw the engine's meters).
- Choices to confirm, round 2:
  - ADR-0130's canvas defaults: a new profile gets the Dual set (PC
    1920x1080 and Mobile 1080x1920, both at 60 fps), at most 4 canvases,
    a 128 px minimum side, Ultrawide as 64:27 and 43:18, 32:9 as a
    custom size.
  - Studio mode's default shortcuts (Ctrl+Shift+S, T, X and K) and
    default wipe (to the left, soft edge 0.1).
  - Solo stays an after-fader listen on the Monitor bus, or becomes
    solo-in-place (6.1q).
  - The meter look (the peak at 45 % opacity behind a solid RMS, and
    the hold mark) and the stale rule (still for 0.5 s, then to the
    bottom with the clip light kept).
  - Whether the routing editor refuses a Monitor bus that feeds a
    recorded, streamed, VOD or destination mix (ADR-0136).
  - Two additions to the frozen `PreferencesStore`: the recording
    container (ADR-0123) and the automatic remux choice (ADR-0122).
  - Whether 6.1k can be ticked with WebM checked on synthetic Opus only
    and MP4 and MOV at the writer only, and whether a changed track
    layout is converted in the tap (a change to the real-time mixer).
  - Where the patchbay goes: the Production tab, the mixer or its own
    window.
- ADR acceptance, rounds 3 and 4: 29 ADRs were proposed.
  - ADR-0118 Localization catalog and language choice.
  - ADR-0119 Rotation knob, safe areas and canvas menus.
  - ADR-0139 Text sources drawn with the system fonts.
  - ADR-0140 Window keys across restarts, and the pointer in duplication
    frames.
  - ADR-0141 Stinger transitions.
  - ADR-0144 Filter switches, undoable effect edits and the source
    inspector.
  - ADR-0146 Guard the stream's timestamps and report the live stream's
    health.
  - ADR-0148 Replay, Screenshot and the recordings library in the
    Production tab.
  - ADR-0149 Output choices in the preferences.
  - ADR-0151 The patchbay in the mixer dock, its viewport and its
    activity.
  - ADR-0152 Destination mixes on the program pipeline.
  - ADR-0153 Simple and Advanced modes over one audio routing.
  - ADR-0154 Per-source monitoring.
  - ADR-0155 Per-source sync offset.
  - ADR-0156 Third-party audio plugins out of process, and latency
    compensation.
  - ADR-0163 What the program preview draws: effects, text and the
    Program's stinger.
  - ADR-0164 Video device source settings and polled hotplug.
  - ADR-0165 Slideshow sources.
  - ADR-0166 Canvas preview switches and fullscreen projectors.
  - ADR-0167 Capability report and graceful fallbacks.
  - ADR-0168 Item shortcuts in the item menu, and the overlay's cursors.
  - ADR-0169 Patchbay context menus, and the dock following the routing
    mode.
  - ADR-0170 Meters on processor nodes.
  - ADR-0173 Audio file sources.
  - ADR-0176 File splitting on the program pipeline, its names and its
    setting.
  - ADR-0177 Remuxing Matroska and WebM recordings, and the remux at
    exit.
  - ADR-0178 Stream profiles per destination.
  - ADR-0179 Upload estimate before Go Live, and an optional stream
    relay.
  - ADR-0180 Feeding the virtual camera from the program.
  - Amended, still Proposed: ADR-0084 (a full write finishes in the
    reserve), ADR-0121 and ADR-0123 (the app's replay and the program
    recorder's containers), ADR-0129 (the collection menu), ADR-0130
    (the saved canvas set and Settings > Video), ADR-0135 and ADR-0153
    (pointers to ADR-0151 and ADR-0169).
- New dependency, not approved: `resvg` 0.49 (Apache-2.0 OR MIT) became
  a direct dependency of `openrecord-compositor` in `c692fc3`, to draw
  text sources. It was already in `Cargo.lock` through GPUI, so no
  package was added, but the rule asks for approval. Approve it, or ask
  for text to be drawn another way.
- New dependency, not approved: `ring` 0.17 (its own licence terms:
  ISC-style and Apache-2.0, checked by cargo-deny) became a direct
  dependency of `openrecord-plugins` in `ec53054b`, for the SHA-256 hashes
  and signatures of plugin packages (ADR-0233). It was already in
  `Cargo.lock` through the TLS stack, so no package was added, but the
  rule asks for approval. Approve it, or ask for hashing and signatures
  done another way (signatures would then wait).
- Choices to confirm, rounds 3 and 4:
  - Panels thicken past the 80 % floor (up to 87 %) when the window tint
    is thin, and faint captions turn toward the muted colour (11.3b);
    ADR-0115 is free if this trade-off should be recorded.
  - Logs that name a window source now show its program's file name and
    window class, never its title (ADR-0140).
  - The stinger's limits (1,200 frames, 1 GiB decoded) and halfway as
    its default cut point (ADR-0141).
  - A "Blend and filters…" entry in the item menu for the source
    inspector, and where its panel sits (ADR-0144).
  - A Duplicate key on Windows (ADR-0026 left it out), and whether the
    canvas takes the rail's F2, Delete and Alt+Up/Down keys or its menu
    hides them (ADR-0168).
  - Whether Tab reaches a strip's trim before its clip button (a test
    now locks in clip first).
  - Keeping the interface language needs a new field in the frozen
    `PreferencesStore` (ADR-0118); a native French speaker should read
    `crates/ui/src/locale/french.rs`.
  - Plugins (ADR-0156): each licence statement of
    `docs/architecture/audio-plugins.md`, written from memory,
    especially the VST3 SDK licence and the "VST3" name; hosting after
    V1 with CLAP first, or never; consent alone or a known-plugin list;
    whether a recording's aligned latency may grow while it runs.
  - Negative sync offsets, which would run the whole mix later, or keep
    refusing them (ADR-0155).
  - The routing mode a new user sees: Advanced now, Simple possible
    (ADR-0153).
  - Monitoring a headset microphone on the same headset, refused today
    (ADR-0113, ADR-0154).
  - Whether the fallback when a stream has more mixes than engine taps
    is shown to the user (ADR-0152).
  - Whether a real upload measurement is wanted, and against which
    server, as it sends data over the network (ADR-0179).
  - TikTok is marked landscape in the platform catalog, so its automatic
    canvas is PC; only Instagram gets Mobile (ADR-0178). A destinations
    file with a stream profile is format 2, which older builds refuse.
  - An audio file that has ended starts again when loop is turned on;
    and which scene event should restart a file (ADR-0173).
  - Proposed `TASK.md` sub-items: 5.1b (collection menu), 5.4c (rotation
    knob, safe areas, canvas menus), 6.4b (sync offset), 11.7h (Audio
    page) and 11.7i (General, Advanced and Privacy).
- ADR acceptance, rounds 5 and 6 and the first cross-section round: 29
  ADRs were proposed.
  - ADR-0157 High-contrast palette following the system.
  - ADR-0158 Localization coverage and text made off the draw path.
  - ADR-0159 Settings archive: export, import and reset.
  - ADR-0160 Changeable shortcuts of the Production tab.
  - ADR-0161 Interface scale and motion in the display settings.
  - ADR-0162 Transport bar resource and output indicators.
  - ADR-0181 Enhanced RTMP multitrack audio for the VOD track.
  - ADR-0182 Colours on every node, and track labels edited from the
    mixer and the matrix.
  - ADR-0183 Audio devices in Settings.
  - ADR-0184 Sends to Aux buses, before and after the fader.
  - ADR-0186 Routing views follow each other's changes and share gesture
    numbers.
  - ADR-0189 OAuth sign-in with PKCE and a loopback redirect.
  - ADR-0190 Stream titles per destination, and platform terms on
    simultaneous streams.
  - ADR-0191 Which canvases and audio tracks a recording records.
  - ADR-0193 Video file sources.
  - ADR-0194 The Program view of studio mode, its shared captures and
    its stingers.
  - ADR-0195 Fades and wipes in the program preview.
  - ADR-0196 Display regions and the display picker.
  - ADR-0197 Source statuses in the source tree and the inspector.
  - ADR-0198 Cheaper CPU source filters, and filtered copies kept
    between preview frames.
  - ADR-0199 The monitor playback output.
  - ADR-0200 Routing node kinds, and latency compensation run by the
    engine.
  - ADR-0201 WASAPI device periods and process loopback streams.
  - ADR-0204 Stem export of recorded audio tracks (no row in the ADR
    index yet).
  - ADR-0212 The packet store's medium port, cursors, retention and
    hand-off.
  - ADR-0213 The delayed output timeline in whole frames, and audio at
    splices.
  - ADR-0214 Chat providers, moderation, sanitizing and rate limits.
  - ADR-0215 The plugin host interface, a versioned protocol on standard
    input and output.
  - ADR-0216 Upgrade fixtures, soak and leak tests, and the hardware test
    plan.
  - Amended, still Proposed: ADR-0084 and ADR-0118 (the app's wiring),
    ADR-0109 (the patchbay shares the stale rule), ADR-0163 (by ADR-0195
    and ADR-0198), ADR-0169 (by ADR-0182), ADR-0156 (by ADR-0200),
    ADR-0087 (by ADR-0214) and ADR-0095 (by ADR-0161); ADR-0213 refines
    ADR-0089. ADR-0200 also amends the accepted ADR-0021.
  - "Amended by" lines were added to the header of the accepted ADRs
    0002, 0008, 0010, 0012, 0013, 0017, 0018, 0019, 0021, 0022 and 0025,
    though the index calls accepted ADRs immutable; no decision text
    changed. Keep the convention and write it into the index or the
    template, or ask for it to be undone.
- Choices to confirm, rounds 5 and 6 and the first cross-section round:
  - A canvas set never saved now gives Record and Go Live 60 fps (the
    standard set), where they used 30 fps before.
  - With the studio row's target on Mobile only, clicking a scene no
    longer changes what the PC outputs compose.
  - Whether fades and wipes on Record and Go Live need a transition
    port to match the preview's mixing (ADR-0195); today they are cuts.
  - Twitch taking a second RTMP audio track (the VOD track): no official
    page backs it; confirm it, or set Twitch's `rtmp_audio_tracks` back
    to 1 (ADR-0181).
  - The Enhanced RTMP fields written from memory: `capsEx` 0x02 and
    `audioFourCcInfoMap` in `connect`, a legacy track 0 beside
    multitrack track 1, and no MultichannelConfig packet; check each row
    of ADR-0181's table against the specification.
  - The stream title APIs (`METADATA_APIS`: Twitch, Kick, YouTube) and
    each platform's terms on simultaneous streams, written without
    reading their pages (ADR-0190); whether a title failure shows in
    the Channels panel.
  - OAuth: register the app with each platform as
    `docs/accounts/oauth.md` says, and accept its adapters in
    `openrecord-updates` (ADR-0189).
  - The Twitch chat details and `docs/accounts/chat-providers.md`,
    written from memory (ADR-0214).
  - A WebAssembly runtime (wasmtime's long-term-support line) as a new
    dependency, a bin target for the example plugin in an adapter crate,
    and confinement of process plugins (ADR-0215).
  - A reset deletes the stream keys before keeping the old destinations
    file, and an imported destination list keeps its profile identifier
    (ADR-0159).
  - The indicator thresholds (85 and 95 % for CPU, GPU and the encoder,
    90 and 95 % for memory, 1 % of frames dropped) and four figures in
    the full bar (ADR-0162).
  - Lowering the interface scale above 100 % in windows smaller than
    1440 x 900 (ADR-0161).
  - "N aux" as the strip's wording, and whether a strip shows its sends
    twice (ADR-0184, ADR-0186).
  - Padding every audio output to the slowest path, at the cost of
    latency (ADR-0200).
  - A 1200 s delay keeps about 1206 s of content (1262 s at the largest
    margin), where 17.2b says at most 1200 s; and a byte medium port in
    place of ADR-0089's record port (ADR-0212).
  - French key names (Maj, Suppr), the decimal comma in decibel
    readouts, and the effects editor's strings, still English.
