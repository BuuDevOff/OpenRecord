# Recording and the library

Part of the [Open Record user guide](../user-guide.md).

## Record

**Record** (Ctrl+Shift+R) starts a recording; the same button reads
**Stop** while one runs. The timer beside it shows how long it has run,
and **Pause** and **Resume** pause it: the paused span is cut from every
track, so the file plays on without a gap. When a recording cannot be
paused, the button says so. The status line under the controls names
the file being written and, once it is saved, offers **Show in folder**.

Closing Open Record while it records or streams asks first. **Keep running**
changes nothing; **End and close** ends both at once, finishes the file and
closes. What an Instant Delay still holds is then not shown to the viewers: to
let it play out, use **End Live** first.

What gets recorded:

- **The picture:** the active scene, or studio mode's Program, composed at
  the size of the first canvas of Settings > Video (the PC canvas by
  default). With an H.264 encoder ([which one](#which-encoder)) it is
  encoded at that size and the canvas's frame rate; without one in software AV1, made smaller (640×360 for
  a 1920×1080 canvas) at 30 fps at most. A scene
  without a source is recorded in black. Record and Go Live both need a
  scene. Sources that are not drawn are counted next to Record.
- **Sound:** the tracks the audio routing records, in AAC unless another
  codec is chosen for them in Settings > Audio; Desktop Audio
  by default. Without sound the recording still starts and says why.

### Which encoder

On Windows, Open Record uses the first of these that works:

1. NVIDIA's NVENC, with driver 570 or newer;
2. the H.264 encoder the graphics driver gives to Windows (AMD, Intel and
   others), which the first Record or Go Live gives a short trial;
3. the software H.264 encoder that comes with Windows;
4. software AV1, made smaller, if there is none of them (Windows N without
   the Media Feature Pack).

The Record hint and Settings > Output name the one in use, and Settings >
Output says why each one before it is not used. If the second or the third
does not open when you record or go live, the next one takes its place
until you start Open Record again, and Record says so. AMD's encoder was
tried on one chip. On the Intel computers that sent a report, the software
encoder ran instead of Intel's. The software H.264 encoder uses the processor: if frames are lost, choose a smaller canvas or 30 fps in Settings > Video.

While it is written, a recording has a recovery journal next to it
(`.orjournal`), so a crash loses at most the last moments
([Recovery](recovery.md)). The journal goes once the recording is finished
without a problem.

Not checked by hand in the app's window for this guide: pause, file
splitting, the disk space stop and the formats other than MP4 are
covered by tests.

## Settings > Recording

- **Folder.** **Recordings folder**: `Open Record` in your Videos folder
  by default. Recordings go in its `Record` folder, clips in `Replay` and
  pictures in `Screenshot`; files made before that stay where they are and
  are still listed. **Choose…** picks another folder, **Use default** goes back,
  **Open folder** opens it. If the chosen folder cannot be reached,
  recording does not start and nothing is written elsewhere. If it says
  that **Windows protects this folder**, Windows' controlled folder access
  is on: allow Open Record in Windows Security, or choose another folder.
- **Output.**
  - **Recording format**: **MP4**, **Classic MP4**, **MOV**, **MKV** or
    **WebM**. Every format keeps what was written before a crash: Classic
    MP4 and MOV are written like MP4 and finished when the recording
    stops. A format that cannot hold the picture or the sound is refused
    by name before anything is written: MKV takes everything, MP4 the
    sound in AAC or Opus, MOV in AAC only, and WebM an AV1 or VP9 picture
    with Opus sound.
  - **Recording codec**, shown where there is a choice. **Automatic**, the
    default, records in AV1 when the graphics card encodes it (GeForce
    RTX 40 and later) and neither a stream nor the clips run; with them
    the recording shares their encoder, in H.264. **Same as the stream**
    always records in the codec Go Live uses, which more video editors
    read. **AV1** records in it beside a stream too. A recording in AV1
    does not fill the replay buffer. **VP9**, for MKV and WebM, is encoded on the
    processor, 1280×720 at 30 frames per second at most; Go Live keeps its
    usual codec, and such a recording neither fills the replay buffer nor
    is converted to classic MP4. It needs Microsoft's **VP9 Video
    Extensions**; without them the page says that VP9 is not offered. If
    they are missing when a recording starts, MKV is recorded in the usual
    codec with a note, and WebM is refused when that codec is H.264.
  - **Replay buffer**: **Replay length, in seconds** (1 to 1200) and
    **Replay memory, in MB** (1 to 4096).
  - **Convert finished recordings**: **Off** or **Classic MP4**, which
    copies each recording that stopped cleanly into a classic MP4 beside
    it when the disk has room; the recording itself is kept. A
    notification says when the copy is done or could not be made.
- **File names.** A **File name pattern** with `{date}`, `{time}`,
  `{canvas}`, `{scene}` and `{counter}`. `{scene}` is the scene on air
  on the canvas recorded when the recording starts. A name that is taken gets a number; no file
  is overwritten.
- **File splitting.** **New file after, in minutes** and **New file
  after, in MB**: once a file reaches a limit, the recording goes on in a
  new file from the next keyframe, named after the first with a part
  number. Each part has its own recovery journal until the recording is
  finished. Leave both empty to
  record one file.
- **Disk space.** **Say space is low under** and **Stop under**, in GB.
  While recording, the app also holds an emergency reserve on the drive
  (its size is in [Settings > Recovery](recovery.md#settings--recovery))
  and stops the recording, with its file finished, before the disk is
  full; the notice says so.
- **Canvases and tracks.** **Canvas** (**PC**, **Mobile** or **Both**)
  and **Every track** or the tracks you pick. **Both** records two files
  from one start, one per canvas; the canvas's name ends each file's name
  unless the pattern holds `{canvas}`. The canvas must be turned on in
  Settings > Video (for example **PC and Mobile**). Each
  canvas other than the first is composed on a pipeline of its own,
  at its own size and frame rate; a canvas with no scene on air there
  does not start rather than record the display. Without an
  H.264 encoder the software AV1 encoder makes every canvas smaller and may drop frames when it
  encodes two at once. Both canvases were recorded at once with NVENC on a virtual
  Linux screen.


## Settings > Output: the video encoder

The **Video encoder** section sets the encoder Record and Go Live use;
it starts with "Settings for" and the encoder's name. Depending on what
the encoder offers:

- **Rate control**: **Constant bitrate**, **Variable bitrate**,
  **Constant quality** or **Constant QP**;
- **Bitrate (kbit/s)**, **Peak (kbit/s)** or **Quality**;
- **Keyframe interval (s)** (streaming platforms ask for 2 seconds);
- **B-frames**, **Preset** (**Fastest**, **Fast**, **Balanced**,
  **Quality**, **Best**) and **Low latency**.

The settings apply from the next start of Record or Go Live. With an
H.264 encoder, Record and Go Live share one capture and one video encoder.

## Replay and screenshots

- **Replay** saves the last seconds of the program to the recordings
  folder. With an H.264 encoder it fills while a recording or a stream runs;
  without one only a stream fills it, as Settings > Recording says. Its
  length and memory are set under **Replay buffer**. It keeps the first
  canvas turned on in Settings > Video, the PC one by default: with only
  the Mobile canvas recorded or streamed beside it, Replay says so and
  saves nothing. Turn the PC canvas off to keep the Mobile one.
  F8 does the same as the button: see [Hotkeys](hotkeys.md).
- Right-click **Replay** or **Clips** to choose how long a clip is, from 15
  seconds to 20 minutes. From the keyboard, press Shift+F10 on the button. The
  menu says the most memory each length may take, and gives a longer clip the
  memory it needs. It never lowers a limit you set yourself. **More settings**
  opens Settings > Recording for another length. The change applies at once and
  keeps the seconds already held.
- **Screenshot** saves the picture of the PC canvas that is on air as a PNG
  in the recordings folder; in studio mode, the Program and never the
  Preview. It is taken from what the Production tab draws: the PNG has the
  size the picture is drawn at there (1920×1080 at most, less in a small
  window or under a lower **Preview quality**), not the size of the canvas,
  and there is nothing to save while the PC canvas's preview is turned off
  or cannot be seen, even while you record.
- The status line names the saved file and offers **Show in folder**.

### Clips while you play

To clip without recording or streaming:

1. In Settings > Recording > Saved clips, set **Keep clips ready** to
   **Always**, or press
   **Clips** in the Production bar of a wide window. This also lets the clip
   shortcuts work while Open Record is in the background.
2. Play in full screen or borderless. Press F8 to save the last moments to
   the recordings folder. For a game in a window, put it in your scene.

The dot on the **Replay** button shows that clips are on. A yellow dot means
that nothing is being kept: point at the button to read why. Open Record tries
again every few seconds.

- The sound of your recorded tracks is captured, a microphone included, and
  everything in your scene when it is what clips show, a camera included. Nothing is written to the disk
  until you save a clip, unless you keep long clips on the disk.
- The setting is kept, so clips are ready again at the next start. In safe
  mode they stay off.
- It needs an H.264 encoder on the graphics card, which works for as long as
  clips are on.
- A clip is as long as **Replay length**, or shorter when **Replay memory** is
  full first. At 20 Mbit/s, one minute takes about 150 MB.
- Starting or stopping a recording or a stream keeps the seconds already held.
  They start again from empty when the canvas, encoder or audio track settings
  changed since. While a recording is paused, clips are paused too.
- When a game or another program fills the screen in front, clips show it
  instead of your scene. Recordings and streams always show your scene, and so
  do clips while one runs. **Show the full-screen game** turns this off.
- **Keep long clips on the disk** keeps the last moments in a file of the
  Instant Delay folder instead of memory, so that **Replay length** is kept whole
  up to 20 minutes whatever **Replay memory** says. The disk is written all the
  while clips are on. The page shows the size of the file, or why the clips stay
  in memory when the disk refuses.
- **Canvas of clips** chooses the PC canvas, the Mobile one or both. With both,
  a clip makes two files, the second ending in `.mobile`, and clips take twice
  the memory and a second encoder. The Mobile canvas must be on in Settings >
  Video, and shows its scene, never the full-screen game.
- **Audio tracks** chooses what a clip holds. Until you save one, every recorded
  track is kept ready.
- Shift+F8, Ctrl+F8 and Alt+F8 save the last 15, 30 and 60 seconds. You can
  change the lengths, but a clip is never longer than what is held.
- A notice over the game and a short sound tell you whether a clip was saved.
  The notice leaves after 2.5 seconds. **Show a notice over the game** and
  **Play a sound** turn them off.
  Both stay silent while you record or stream, because they would end up in
  it. A clip saved soon after another can contain the sound. A game in
  exclusive full screen may hide the notice, and may not be captured: use its
  borderless mode.

Games, on Windows:

- A clip takes the name of the game that fills the screen, as in
  `Replay 2026-12-22 14-03-05 Hades II.mp4`. **One folder per game** also puts
  it in a folder of that name, inside `Replay`.
- Open Record tells the game from the file name of its program. **Programs
  seen in full screen**, in Settings > Recording, lists them: correct a name,
  or turn off what is no game. The list stays on this computer.
- **Keep clips ready while a game is open**, off at first, starts clips when a
  game fills the screen and stops them when it closes. Turning clips off in
  Production then lasts until that game closes.

On Windows, an icon near the clock shows the window, saves a clip, turns clips
on or off, and quits. Two choices, off at first, use it:

- **Keep clipping when the window closes** hides the window instead of ending
  Open Record, while clips are on. During a recording or a stream, closing the
  window asks first, as below.
- **Start with Windows** opens Open Record with your session, hidden if it keeps
  clipping without its window. If you turned it off in the settings of Windows,
  turn it back on there. Turn it off before you uninstall Open Record.

**Limit the space clips take**, off at first, moves the oldest clips to the
Recycle Bin when a new one is saved past the limit, after a warning. It leaves
out favorites, clips you moved or changed, and clips saved before this
setting existed. The Recycle Bin still uses the disk until you empty it.

## Recordings of sources

Besides the main recording, up to eight other recordings can run at once, each in
a file of its own: a source with or without its filters, a group, a scene (on air
or not), or a canvas. Open the **Recordings** panel of Production, or
**Settings > Recording**, and press **Add a recording**.

- Each has its own size, pictures a second, codec, encoder, bitrate, format, sound
  tracks, folder, file name and shortcut.
- A display, a window, a game or a camera is recorded once it is a source of a
  scene. It is captured once, however many recordings show it at the pictures a
  second of your canvases or fewer.
- **Start and stop with the main recording** makes it follow Record. Otherwise it
  starts by itself, with its button, **Start all** or its shortcut.
- Two that show the same thing with the same picture settings share one encoder.
- One that cannot start, or whose disk is full, says why in its row. The others, the
  main recording and the stream go on.
- Settings change once it is stopped. A pause of the main recording does not pause
  it.
- The sound is that of the recorded tracks of the mixer, not of the source alone. To
  record one source's sound, give it a track of its own and choose **Some tracks**.
- Stop them before you open another scene collection: one that runs goes on with an
  empty picture.
- A rule of Advanced Automation on the recording means the main one.
- If the graphics card refuses one more encoder, choose **Processor**. AV1 on the
  processor is recorded smaller, at 640 x 360 pixels at most.
- The animation of an item does not play in the recording of a scene, a group or a
  source: the items stay at their own places. The recording of a canvas shows it.
- Splitting into parts, automatic conversion and VP9 are for the main recording only.
- Each recording that runs keeps its own reserve of free space in its folder.

What it costs: nothing while none runs, with one exception: one that follows the
main recording and asks for more pictures a second than every canvas makes the
displays and windows be captured at its rate from the launch. Each recording that shows another picture
draws that picture and runs one more encoder; two with the same picture and the
same picture settings add only a file. Keep their pictures a second at or under
those of your canvases: a faster one, started by itself, has its displays and
windows captured a second time.

Measured once, on an RTX 3090 Ti, with still pictures in H.264 at 1920 x 1080 and 60
pictures a second: one more recording of another picture took about 60 MiB of the
graphics card's memory and 81 to 85 MiB of the computer's; one more of the same picture
took none on the card. Sources that move were not measured.

Files in a folder outside the recordings folder are not listed in the Library. If
Open Record is cut short, the recovery report looks in those folders too.

## The Library tab

**Library**, between Production and Settings, shows what Open Record made
in the recordings folder and nothing else, in three lists: **Recordings**,
**Replays** and **Screenshots**. A file that another program made is left
out, whatever its name.

- In **Replays**, **Game** shows the clips of one game, or your **Favorites**.
  **Add to favorites**, beside a clip, marks it with a star: a favorite is
  never removed to make room.
- The files are cards in a grid. The arrow keys, Page Up, Page Down, Home and
  End move from card to card, and Enter plays the one chosen.
- **Search by name** finds the files whose name holds every word typed. The
  drop-downs beside it change the order, which files are shown by their state,
  and how recent they are.
- Leave the pointer on a video to see it play on its card, without sound, for
  30 seconds at most.
- Choose a video to see it beside the grid, or double-click it to play it.
  **Close** or Escape gives the whole tab back to the grid. Space or Enter
  on the picture plays and pauses; on the position, the arrow keys, Page
  Up, Page Down, Home and End move in the video. The sound goes to the default
  listening device and enters no mix; if you also capture the desktop
  sound, it is captured like that of any program.
- To keep a part of a video, go to its start and press **Start here**, then to
  its end and press **End here**, and press **Save this part**. The part is a
  new file with `.cut` in its name, and the first one stays as it is. Nothing
  is encoded again, so the part may start a few seconds before the place
  chosen.
- **Save the exact part** starts and ends on the exact pictures. Only the few
  pictures the cut needs are encoded again, with the encoder of your
  recordings. When the video was made with another encoder or other settings,
  or in HDR, the app says so and offers to save the part from a little
  earlier instead. On Windows only for now.
- **Vertical version** makes a 9:16 copy of a video for phones. A frame
  appears over the picture: drag it, or move it with the arrow keys, Page Up,
  Page Down, Home and End, then press **Save the vertical version**. It holds
  the part you chose, or the whole video. The new file has `.vertical` in its
  name, and the first one stays as it is. Every picture is encoded again, so
  a long video takes time; **Cancel** stops it. On Windows only for now.
- Choose a screenshot to see it whole, or at 100, 200 or 400 %. Drag it or
  turn the wheel to move over it.
- A replay you renamed is listed with the recordings.
- Videos play on Windows only for now. For AV1 or VP9, Windows may need
  its extension; the player says so.

## The recordings library

**Library** in the transport bar, or Ctrl+Shift+L, opens the
**Recordings** list of the recordings folder, with each file's age,
duration, size and format, and its state (for example **Being
recorded**, **Repaired copy**, or "Interrupted: the recovery report can
repair it").

- **Sort** (**Newest first**, **Oldest first**, **By name**, **Largest
  first**, **Longest first**) and **Show** (**All files**, **Finished**,
  **Repaired copies**, **Needs a look**, **Being recorded**).
- **Refresh**, **Open folder**, **Show in folder** and **Copy name**.
- **Convert to MP4** copies a recording into a classic MP4 next to it;
  the recording stays. It can be cancelled.
- **Export stems** writes each audio track to a WAV file named after the
  track, in a folder next to the recording. Tracks in **AAC** and **PCM**
  only: Open Record cannot decode **Opus** or **FLAC** yet, so those tracks
  get no file and are named once the export ends.
- **Delete** asks first, then moves the file to the Recycle Bin, from
  where you can restore it. A file being recorded cannot be deleted.

Not checked by hand for this guide: the delete and its restore from the
Recycle Bin.
