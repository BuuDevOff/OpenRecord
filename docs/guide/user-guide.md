# Open Record user guide

This guide describes what the app does in the code of `main` as of
2026-12-22, checked against commit `af471e9c`. It is split into one page
per topic; this page is the index, with what you need before you start
and a tour of the window.

Open Record is pre-alpha. It runs on Windows only, most of what these
pages describe is covered by automated tests rather than tried by hand,
and each page says what has not been checked. Where something is not in
the app yet, the page says so instead of describing a plan. The roadmap
is [`TASK.md`](../../TASK.md); the evidence for each feature is in
[`docs/progress.md`](../progress.md).

## Topics

1. [Scenes and sources](user/scenes-and-sources.md): scene collections,
   the kinds of source, arranging items on the canvas, filters, and
   studio mode.
2. [Audio routing and the mixer](user/audio.md): inputs, mixer strips,
   effects, monitoring, the routing matrix and the patchbay.
3. [Recording and the library](user/recording-and-library.md): Record,
   formats and file names, the video encoder, replays, screenshots and
   the recordings library.
4. [Streaming and multistream](user/streaming.md): destinations, Go Live
   on several channels, the chat, the virtual camera and the adaptive
   resources.
5. [Instant Delay](instant-delay.md): holding the stream back by a delay
   you choose, what it protects and what it cannot.
6. [Recovery](user/recovery.md): recordings cut short by a crash, the
   recovery report, crash logs and safe mode.
7. [Themes and appearance](user/appearance.md): Dark Glass and Light
   Glass, the glass settings, the interface scale, motion and layouts.
8. [Hotkeys](user/hotkeys.md): every shortcut, changing them, and the
   shortcuts that work while Open Record is in the background.
9. [Plugins and the marketplace](user/plugins-and-marketplace.md): what
   the Plugins page does today and what the Marketplace tab is.
10. [Settings backup and accounts](user/backup-and-accounts.md):
    exporting, importing and resetting your settings, and connecting
    platform accounts.
11. [Other settings](user/other-settings.md): language, notifications,
    canvases, the System section, privacy and updates.

## Before you start

- **Platform.** Windows; it has been run on Windows 11 only. The app
  builds on Linux and macOS, but there it captures nothing, opens no
  audio device and cannot record or stream; it has never been run there.
- **Installing.** Take the Windows installer
  (`OpenRecord-<version>-windows-x64-setup.exe`) from the
  [releases page](https://github.com/BuuDevOff/OpenRecord/releases). It
  needs no administrator rights. It is not code-signed: when Windows warns
  about an unknown publisher, choose More info, then Run anyway. To build
  from source instead, follow the [README](../../README.md#build).
- **GPU.** With an NVIDIA GPU (driver 570 or newer) Record and Go Live use
  the NVENC hardware encoder. On another GPU they use the H.264 encoder
  its driver gives to Windows, or the software H.264 encoder of Windows
  ([details](user/recording-and-library.md#which-encoder)); neither AMD's
  nor Intel's has been tried yet. Without any they fall back to the software
  AV1 encoder, your canvases made smaller (640×360 for 1920×1080).
- **What has been tried by hand.** The app has been opened on one
  Windows 11 machine, and a 5-second recording of the primary display was
  measured (150 frames at 30 fps, none lost, NVENC H.264). No recording
  with sound has been made from the window, no microphone or camera has
  been opened by the app, and no stream has been sent to a real platform.

## The window

The window has its own title bar with four tabs: **Production**,
**Library** ([what Open Record made](user/recording-and-library.md#the-library-tab)),
**Settings** and **Marketplace**.

**Production** is where you build scenes, watch the preview, mix the
sound, record and go live. It holds:

- the **scenes rail** on the left: the scene list, the scene collection
  button under it, and the source tree of the scene you picked;
- the **preview stage** in the middle: the PC canvas (labelled
  "PC · 16:9") and the Mobile canvas ("Mobile · 9:16") side by side,
  each with the scene laid out for it;
- the **studio row** above the stage, with the **Studio mode** switch
  and the transition used (see [studio mode](user/scenes-and-sources.md#studio-mode));
- the **Audio mixer**, docked under the stage or on the right (**Dock
  below**, **Dock right**);
- the **Channels** panel on the right, one row per destination;
- the **transport bar** along the bottom: **Record** with its timer and
  **Pause**, **Go Live**, the Instant Delay control when the app runs
  one, **Replay**, **Screenshot**, **Virtual camera**, **Library**,
  **Chat**, and the resource readouts (CPU, GPU, encoder, memory, video
  memory, dropped frames, and the free disk space while recording).

The rails and the mixer can be resized with the pointer or the keyboard,
panels can be hidden or folded, and the Layout menu saves up to 8 layouts
by name, renames them (F2) and deletes them after a question.
Ctrl+Shift+F shows the preview alone; Esc brings the layout back. The
layout is kept in `workspace.json` in your settings folder.

The scenes, the channels, the mixer, the chat, the performance panel and
the recordings can each move to a window of their own, on another display
for instance: press the arrow leaving a frame in the panel's header. The
panel returns to the main window when you close its window, press its
return button, reset the layout or unplug its display. The panels that
were out open in their windows again at the next start; a chat opened
that way waits for "Join the chats". In safe mode everything stays in the
main window.

Ctrl+Shift+P opens the performance panel: render times, dropped frames
by stage (capture, canvas, encoder, network), audio underruns and the
upload of each channel. Ctrl+Shift+C opens the chat drawer
([Streaming](user/streaming.md#the-chat)).

**Settings** is a rail of pages, in this order: General, Appearance,
Accounts, Destinations, Output, Recording, Recovery, Instant Delay,
Video, Audio, Virtual camera, Hotkeys, Plugins, Advanced, Privacy and
Updates. Ctrl+F moves to the **Search settings** field above the rail:
it finds pages, their sections and the settings of several pages, and
Enter opens the result.

**Marketplace** browses the plugin registry you name in your settings
folder, with a search and categories; Open Record has no registry of its
own, and the tab says so when none is named. It leads to Settings >
Plugins, where a plugin is installed from its files
([Plugins and the marketplace](user/plugins-and-marketplace.md)).

Every control of the Production tab can be reached with Tab and
Shift+Tab, shows a focus ring and a tooltip, and carries a name for
screen readers. Not checked: whether a screen reader such as Narrator
reads those names.

## Not there yet

These are not in the app, or are in the code but not reached by the app.
Each topic page gives the details.

- Linux and macOS capture, audio devices, recording and streaming.
- Arranging sources by hand on the Mobile canvas.
- Alerts for new followers and donations.
- An online plugin registry for the Marketplace tab, and plugins that add
  an audio effect or a destination (one can already show pictures or a text
  in a scene, and give a sound).
- In Instant Delay, a warning on screen when the disk runs low
  ([Instant Delay](instant-delay.md#not-in-the-app)).

## Screenshots to add

> **Owner:** this guide has no screenshot, as no app window was opened to
> write it. Suggested captures, each labelled with the commit, Windows
> build and display scale:
>
> 1. The Production tab with its parts named (scenes rail, stage, mixer,
>    Channels, transport bar).
> 2. The Add menu of the source tree.
> 3. An item selected on the PC canvas, with handles, knob and guides,
>    and the transform editor.
> 4. Studio mode with the Preview and the Program.
> 5. A mixer strip and its effects editor.
> 6. Settings > Audio in Simple mode and in Advanced mode.
> 7. Settings > Recording and Settings > Output.
> 8. The recovery report.
> 9. Settings > Destinations with a destination's stream profile.
> 10. Settings > Appearance in Dark Glass and in Light Glass.
> 11. Settings > Hotkeys with the In background switches.
> 12. The Instant Delay control and its menu.
