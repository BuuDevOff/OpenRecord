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

## Scenes in Record and Go Live (branch `v1/scene-program`, once merged)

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
