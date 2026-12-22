# Open Record user guide

This guide describes what the app does in the code of `main` as of
2026-12-22 (checked against commit `d114e74`). Open Record is pre-alpha: it
runs on Windows only, most of what is described here is covered by
automated tests rather than tried by hand, and each section says what has
not been checked. Where a feature is not there yet, the guide says so
instead of describing a plan.

Not covered here because it does not exist in the app yet: the
marketplace and plugins, the global chat, alerts and widgets, and the
Instant Delay engine. See [`TASK.md`](../../TASK.md) for the roadmap and
[`docs/progress.md`](../progress.md) for the evidence of each feature.

## Contents

1. [Before you start](#before-you-start)
2. [The window](#the-window)
3. [Scenes and sources](#scenes-and-sources)
4. [Arranging items on the canvas](#arranging-items-on-the-canvas)
5. [Studio mode](#studio-mode)
6. [Audio: inputs, mixer and routing](#audio-inputs-mixer-and-routing)
7. [Recording](#recording)
8. [Replay, screenshots and the library](#replay-screenshots-and-the-library)
9. [Recovery after a crash](#recovery-after-a-crash)
10. [Streaming and destinations](#streaming-and-destinations)
11. [Virtual camera](#virtual-camera)
12. [Themes and appearance](#themes-and-appearance)
13. [Language](#language)
14. [Keyboard shortcuts](#keyboard-shortcuts)
15. [Updates, privacy and where data is kept](#updates-privacy-and-where-data-is-kept)
16. [Not there yet](#not-there-yet)
17. [Screenshots to add](#screenshots-to-add)

## Before you start

- **Platform.** Windows; it has been run on Windows 11 only. The app
  builds on Linux and macOS, but there it captures nothing, opens no audio
  device and cannot record or stream; it has never been run there.
- **Installing.** There is no published release yet. Build the app from
  source as the [README](../../README.md#build) says, and use a release
  build to record.
- **GPU.** With an NVIDIA GPU (driver 570 or newer) Record and Go Live use
  the NVENC hardware encoder and compose your scene. Without one they fall
  back to the software AV1 encoder at 640×360 and capture the primary
  display instead of the scene.
- **What has been tried.** The app has been opened on one Windows 11
  machine. A 5-second recording of the primary display through the Record
  button's recorder was measured (150 frames at 30 fps, 0 lost, NVENC
  H.264). No recording with sound has been made from the app's window, no
  microphone has been opened, and no stream has been sent to a real
  platform.

## The window

The window has its own title bar with three tabs:

- **Production**, where you build scenes, watch the preview, mix the
  sound, record and go live.
- **Settings**, a rail of pages: General, Appearance, Accounts,
  Destinations, Output, Recording, Recovery, Video, Audio, Virtual camera,
  Hotkeys, Advanced, Privacy and Updates.
- **Marketplace**, a placeholder: nothing can be browsed or installed.

In the Settings tab, Ctrl+F moves to the search field above the rail: it
finds pages, their sections and the settings of the Appearance page, and
Enter opens the result with it marked.

The Production tab holds:

- the **scenes rail** on the left: the scene list, the collection menu
  under it, and the source tree of the scene you picked;
- the **preview stage** in the middle: the PC 16:9 canvas and the Mobile
  9:16 canvas side by side. Only the PC canvas draws a scene; the Mobile
  canvas stays empty in this build;
- the **studio row** above the stage ([Studio mode](#studio-mode));
- the **mixer**, docked under the stage or in the right rail
  ([Audio](#audio-inputs-mixer-and-routing));
- the **Channels** panel in the right rail, one row per destination;
- the **transport bar** along the bottom: Record with its timer, Go Live,
  Replay, Screenshot, the virtual camera control and the readouts (CPU,
  GPU, memory, video memory, and the free disk space while recording).

The rails and the mixer can be resized with the pointer or the keyboard,
panels can be hidden or folded, and the Layout menu saves up to 8 layouts
by name, renames them (F2) and deletes them after a question.
Ctrl+Shift+F shows the preview alone; Esc brings the layout back. The
layout is kept in `workspace.json`.

Every control of the Production tab can be reached with Tab and
Shift+Tab, shows a focus ring and a tooltip, and carries a name for
screen readers. Not checked: whether a screen reader such as Narrator
reads those names (GPUI's link to UI Automation has not been tested).

Ctrl+Shift+P opens the performance panel. Ctrl+Shift+C opens the chat
drawer, which is empty: no chat is connected in this build.

## Scenes and sources

A **scene collection** is a set of scenes kept in its own file. The
collection button under the scene list opens, creates, duplicates,
renames, removes, imports and exports collections. The first time the app
starts with a `scenes.json` left by an older build, that file is copied
into the collection library and left in place.

In the scene list you can add, rename (F2), duplicate, move (Alt+Up,
Alt+Down) and remove scenes (Delete, after a question). Picking a scene
makes it the **active scene**: the preview draws it and you edit it.

**Adding a source.** The Add button of the source tree lists the kinds of
source and the other scenes of the collection, which can be nested in the
current one. What each kind does in this build:

| Kind | Drawn in the preview | Notes |
|------|----------------------|-------|
| Display | yes | Its menu lists the displays, shows or hides the cursor, and opens the display picker (**Display and area…**). The area you choose there is saved, but the preview, recordings and streams still show the whole display. |
| Window | yes | Its menu lists the open windows. Captured with Windows.Graphics.Capture; a system without it can capture displays only. |
| Image | yes | **Choose image…** opens the file dialog. PNG and BMP have been tried; JPEG, GIF and WebP are accepted. |
| Color | yes | A solid colour of a chosen size. |
| Text | yes | **Edit text…**, alignment, size (Larger, Smaller), colour and outline, drawn with the system's fonts. |
| Slideshow | yes, for a list of images | A list of images or a folder, a duration per image, cut or fade, loop or stop, shuffle. The preview does not read a folder yet; Record and Go Live do. |
| Video file | no | The source can be added and its file and playback chosen, but the app says "Video files are not played in this build." |
| Video device | no | The menu lists the cameras and capture cards with their modes, but the app says "Video devices are not available yet." |

The source tree shows what each source is doing (drawn, waiting, or the
reason it is not drawn).

**Organising sources.** Items can be grouped and ungrouped, shown or
hidden (Ctrl+Shift+H), locked (Ctrl+L), renamed, duplicated, moved up or
down the stack, and removed after a question. Shift+F10 or the Menu key
opens the menu of the focused row. Every edit can be undone with Ctrl+Z
and redone with Ctrl+Y or Ctrl+Shift+Z.

**Blend modes and filters.** A scene file can hold a blend mode and a
filter chain per item (colour correction, chroma key, image mask). The
panel that edits them, the source inspector, is written but not yet in
the app, so they cannot be set from the window yet.

## Arranging items on the canvas

On the PC canvas:

- click an item to select it, drag it to move it, and use the eight
  handles to resize it; each drag is one undo step, and Esc during a drag
  cancels it;
- the knob above a selected item rotates it (hold Shift for 15-degree
  steps);
- items snap to the canvas edges, to each other and, while shown, to the
  action-safe and title-safe areas, with guides;
- the arrow keys move the selected item by one pixel, Shift+arrow by ten;
- the item's menu (right click, Shift+F10 or the Menu key) has **Fit to
  canvas** (Ctrl+F), **Stretch to canvas**, **Center** and **Reset
  transform** (Ctrl+R).

The preview runs only while the canvas can be seen; recordings and streams
do not depend on it. Settings > Appearance > Display sets the preview
quality (Full, Balanced or Low draws it at full, three-quarter or half
size).

Not checked on screen: the rotation knob, the safe areas and the canvas
menu were tested headless only.

## Studio mode

Studio mode lets you prepare the next scene while another one is on air.

1. Turn on **Studio mode** in the row above the preview (Ctrl+Shift+S).
2. The stage now shows the **Preview** (the scene you edit) and, beside
   it, the **Program** (what is on air) of the PC canvas.
3. Pick a scene in the scene list: it becomes the Preview.
4. Press **Transition** (Ctrl+Shift+T) to send the Preview to the
   Program, or **Swap** (Ctrl+Shift+X) to exchange them.
5. The canvas choice (Ctrl+Shift+K) sets which canvases a Transition acts
   on: both, PC or Mobile.

The transition is a 300 ms fade. No screen chooses another transition
(cut, wipe or a stinger) in this build, and the choice is not saved.

Outside studio mode, each scene you pick goes on air directly. With
NVENC, Record and Go Live take the PC canvas's Program, so what studio
mode puts on air is what gets recorded and streamed. This path has not
been run on hardware yet.

## Audio: inputs, mixer and routing

Open Record mixes sound in its own real-time engine (WASAPI on Windows).
Everything is saved in `audio-routing.json`.

**Inputs.** By default the routing has one input, **Desktop Audio**: what
the default playback device plays. A microphone is added in the patchbay
(**Add a node…**, then **Microphone**), which takes the system's default
recording device. No microphone has been opened by the app on a real
device yet.

**The mixer.** Ctrl+Shift+M collapses or expands it. There is one strip
per input, bus and track, each with:

- a fader, mute, solo and pan;
- a gain trim from -24 to +24 dB on input strips, applied before the
  effects;
- a stereo meter with peak hold and a clip indicator;
- the strip's Aux sends, before or after the fader;
- a name and colour you can change from the strip's name;
- a monitoring button (Mon, Only or Mon+). **Monitoring is not heard in
  this build:** the app does not open the monitoring output yet.

**Effects.** The FX button of a strip opens its effect chain: EQ,
compressor, limiter, gate and expander, delay, reverb and noise
suppression, up to 16 effects, each with its own bypass, and undo.
Presets can be saved, applied, renamed, deleted, exported to a file and
imported; some presets come built in. The noise suppressor is not a voice
model: a sound held for several seconds counts as noise.

**Routing.** Settings > Audio has two modes over the same routing:

- **Simple** lists the inputs with a volume, a mute and a checkbox per
  track.
- **Advanced** shows the **routing matrix**: sources as rows, tracks as
  columns, connected and set in 1 dB steps by pointer or keyboard, with
  undo. In this mode the mixer dock also has a **Patchbay** tab: a node
  graph with links lit by the meters, groups, search, link gain and a menu
  per node.

The Audio page also sets, per track, whether it is recorded and its AAC
bitrate, which track is the default, and which mix is sent to streams
(the Master mix by default). Nothing on that page changes while a
recording or a stream runs. The device list and buffer sizes on that page
say there is nothing to show: they are not connected in this build.

## Recording

**Record** (Ctrl+Shift+R) starts and stops a recording. The timer beside
it pauses and resumes; the paused span is cut from every track, so the
file plays on without a gap. Pause is not offered while live.

What gets recorded:

- **With NVENC:** the active scene, or studio mode's Program, composed at
  the size and frame rate of the first canvas of Settings > Video (the PC
  canvas by default), in H.264. A new installation with no scene, or a
  scene with no item, records the primary display. Sources that are not
  drawn are named next to Record.
- **Without NVENC:** the primary display in software AV1 at 640×360,
  30 fps.
- **Sound:** the tracks the routing records, in AAC, Desktop Audio by
  default. Without sound the recording still starts and says why.

**Settings > Recording** sets:

- **Folder.** Where recordings go: `Open Record` in your Videos folder by
  default. If the chosen folder cannot be reached, recording does not
  start and nothing is written elsewhere.
- **Output.** The format: MP4 (fragmented MP4), MKV or WebM. A format
  that cannot hold the video or sound is refused by name before anything
  is written. In this build, with NVENC, MP4 and MKV work and WebM is
  refused (it takes neither H.264 nor AAC); without NVENC only MP4 is
  recorded. Also the replay buffer's
  length and memory, and whether each recording that stopped cleanly is
  copied to classic MP4.
- **File names.** A pattern with `{date}`, `{time}`, `{canvas}` (the
  recorded canvas, when one is chosen under Canvases and tracks, otherwise
  nothing), `{scene}` (the scene on air when the recording starts) and
  `{counter}`.
- **File splitting.** A new file every so many minutes or so much size;
  each part has its own recovery journal.
- **Disk space.** The levels at which Record warns and stops. While
  recording, the app holds a 256 MiB emergency reserve and stops the
  recording, with its file finished, before the disk is full.
- **Canvases and tracks.** Which tracks a recording keeps. This build
  records the PC canvas only.

Every recording is written with a recovery journal next to it, so a crash
loses at most the last moments ([Recovery](#recovery-after-a-crash)).

Not checked by hand in the app's window: pause, splitting, the disk space
stop and the copy to classic MP4 are covered by tests.

## Replay, screenshots and the library

- **Replay** saves the last seconds of a running recording or stream to
  the recordings folder; it is available only while one runs. Its length
  and memory are set in Settings > Recording.
- **Screenshot** saves the preview as a PNG in the recordings folder.
- The status line names the saved file and offers **Show in folder**.
- **Library** (Ctrl+Shift+L, or its button in windows at least 1360 px
  wide) lists the recordings with their age, duration, size and format. It
  opens their folder, converts a finished recording to classic MP4,
  exports its audio tracks as WAV files, and deletes it after a question.
  The delete is permanent.

## Recovery after a crash

At each start the app scans the recordings folder on a thread of its own.
When it finds recordings left by a crash, a report lists them. For each
one you can:

- **repair** it to a checked copy: the original is never changed, and
  the whole fragments after a damaged one are kept. Fragmented MP4, MKV
  and WebM files can be repaired;
- **copy the confirmed part** when the journal confirms only part of the
  recording;
- **remove the original** after the copy, only after a confirmation that
  says when the copy is partial;
- **dismiss** one that cannot be recovered, after a question. It is not
  listed again unless the file or its journal changes.

The file being recorded is never touched. The report works from the
keyboard. Settings > Recovery shows what the last check found.

## Streaming and destinations

**Destinations** are the places you stream to. In Settings >
Destinations:

1. Press **Add a destination** and pick a platform from the catalog of 23
   platforms, or a custom server.
2. Enter the server and the stream key. The key is masked, never shown in
   logs, and kept in the operating system's credential store, not in the
   settings files. (A write to the real Windows credential store has not
   been tested.)
3. Optionally set the destination's **stream profile** (canvas, codec,
   bitrate, frame rate, audio) and its stream **title** and **category**.

Destinations can be edited, switched on or off, and removed. Each enabled
destination is a row in the Channels panel of the Production tab.

**Go Live** streams the program (the same picture as Record: see
[Recording](#recording)) with the stream mix to every enabled
destination at once, over RTMP or RTMPS. Each channel shows its status
and whether it is congested, and the transport bar shows how long the
stream has been on air; a failed channel can be retried alone, and one
failing does not stop the others.
A destination whose profile asks for a codec the program does not encode
fails alone.

Limits in this build:

- Only RTMP and RTMPS are sent. SRT and WHIP destinations can be saved
  (with an SRT passphrase), but going live to them fails.
- Titles and categories are kept but not sent to the platforms: signing
  in (Settings > Accounts) is not available yet, so **Connect** stays
  disabled.
- Go Live can check that the stream fits your upload and send to a relay
  instead, but no screen sets the upload speed or the relay yet.
- Go Live has been tested against local servers only; no real platform
  has been tried.

## Virtual camera

The virtual camera lets video-call and other applications see your scene
as a webcam (Windows 11).

- Settings > Virtual camera installs and removes the camera component,
  through one Windows permission prompt, and sets the camera's name.
- The camera control in the Production tab shows its status: not
  installed, ready or running.
- While another application watches the camera, it is fed with the active
  scene.

The install has run on the owner's machine; the camera has not yet been
seen in another application.

## Themes and appearance

Settings > Appearance:

- **Theme:** Dark Glass or Light Glass.
- **Glass:** window opacity, background blur, glow, an opaque mode and
  opaque canvases, and an optional pointer light (off by default).
- **Display:** the interface scale (80 to 150 %, on top of the system's
  scale), the preview quality, and the motion: System, Full or Reduced.
- **Layout presets** for the Production tab.

Your choices are saved and restored at the next start. The palette turns
to a high-contrast form while the system's high contrast is on, and the
page says so. With Motion set to System, the interface stops animating
when the system's animations are off. The glass look has been seen on
Windows 11; the later controls are covered by headless tests.

## Language

Settings > General > Language offers System, English and Français.
System follows the display languages Windows prefers. Your choice applies
at once but **resets when Open Record closes**. Settings and part of the
Production tab are translated; much of the Production tab, the title bar
and the Marketplace tab are still in English only.

## Keyboard shortcuts

Settings > Hotkeys lists every shortcut and lets you change those of the
Production tab; a key already taken is refused with the name of the
action that holds it. Defaults on Windows and Linux (Cmd instead of Ctrl
on macOS for the Production tab):

| Keys | Action |
|------|--------|
| Ctrl+Shift+R | Start or stop recording |
| Ctrl+Shift+S | Turn studio mode on or off |
| Ctrl+Shift+T | Transition: send the Preview to the Program |
| Ctrl+Shift+X | Swap the Preview and the Program |
| Ctrl+Shift+K | Choose the canvases a Transition acts on |
| Ctrl+Shift+L | Open or close the recordings library |
| Ctrl+Shift+M | Collapse or expand the mixer |
| Ctrl+Shift+P | Open or close the performance panel |
| Ctrl+Shift+C | Open or close the chat drawer |
| Ctrl+Shift+F | Show the preview alone, or the whole tab |
| Esc | Close the open panel, or leave preview only |

In the scenes rail and on the canvas (Windows keys):

| Keys | Action |
|------|--------|
| Ctrl+Z | Undo the last scene edit |
| Ctrl+Y or Ctrl+Shift+Z | Redo |
| F2 | Rename the focused scene or source |
| Delete | Remove the focused scene or the selected sources, after a question |
| Alt+Up, Alt+Down | Move the focused scene or source up or down |
| Shift+F10 or Menu | Open the menu of the focused row or the selected item |
| Ctrl+Shift+H | Show or hide the source or item |
| Ctrl+L | Lock or unlock it |
| Ctrl+F | Fit it to the canvas |
| Ctrl+R | Reset its position, size, rotation and crop |
| Arrow keys, Shift+arrow keys | Move the selected item by 1 or 10 pixels |

In the Settings tab, Ctrl+F moves to the search field.

Known gaps: after you change a shortcut, some tooltips still name the
default keys; shortcuts work only while the window has the focus (no
global shortcuts yet).

## Updates, privacy and where data is kept

- **Updates.** Settings > Updates checks the GitHub releases, and Settings
  > General has the switch for checking at startup. A development build
  or version `0.0.0`, which every build is today, never checks.
- **Privacy.** Open Record sends no telemetry and no logs. Settings >
  Privacy says where each kind of data is kept, and Settings > Advanced
  names the logs and the settings folder.
- **Settings folder.** `%LOCALAPPDATA%\OpenRecord` on Windows: the
  preferences, destinations, scene collections, audio routing, workspace
  layout and upload settings, as versioned JSON files. A file that cannot
  be read is moved aside and the defaults are used; a file written by a
  newer build is left untouched. Stream keys are only in the system's
  credential store.
- **What this computer offers.** Settings > Advanced has a System section
  that reports the GPU adapters, the capture APIs and the NVENC driver.

## Not there yet

These are not in the app, or are in the code but not reached by the app:

- Linux and macOS capture, audio devices, recording and streaming.
- Camera and video file sources (they can be added, not drawn).
- The Mobile 9:16 canvas in the preview, and recording more than one
  canvas.
- Editing blend modes and filters (the source inspector).
- Hearing the monitoring bus; choosing audio devices and buffer sizes.
- Choosing the studio mode transition.
- SRT and WHIP streaming; signing in to platforms; sending titles.
- Setting the upload speed and the stream relay.
- Saving the language choice; backup and reset of the settings.
- Projector windows; global shortcuts; system notifications.
- The global chat, alerts and widgets, plugins and the marketplace.
- The Instant Delay engine (planned in [`TASK.md`](../../TASK.md) section
  17).

## Screenshots to add

> **Owner:** this guide has no screenshot, as no app window was opened to
> write it. Suggested captures, each labelled with the commit, Windows
> build and display scale:
>
> 1. The Production tab with its parts named (scenes rail, stage, mixer,
>    Channels, transport bar).
> 2. The Add menu of the source tree.
> 3. An item selected on the PC canvas, with handles, knob and guides.
> 4. Studio mode with the Preview and the Program.
> 5. A mixer strip and its effects editor.
> 6. Settings > Audio in Simple mode and in Advanced mode.
> 7. Settings > Recording.
> 8. The recovery report.
> 9. Settings > Destinations with a destination's stream profile.
> 10. Settings > Appearance in Dark Glass and in Light Glass.
> 11. Settings > Hotkeys.
