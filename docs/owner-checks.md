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
  and Transition, and Ctrl+Shift+S, T, X and K work. In this build the
  preview, recordings and streams still show the Preview.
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
