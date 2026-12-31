# User guide

Open Record is a beta for Windows. Several people have used it on different
computers, but much of it is covered by automated tests only: each page says
what has not been tried.

## Install

1. Download `OpenRecord-<version>-windows-x64-setup.exe` from the
   [releases page](https://github.com/BuuDevOff/OpenRecord/releases) and run
   it. Windows asks for your permission once, and the virtual camera is
   installed too unless you turn it off.
2. Windows warns about an unknown publisher, as the app is not code-signed
   yet. Choose **More info**, then **Run anyway**.

Open Record goes in `Program Files\Open Record` unless you choose another
folder under **Install in**: write it, or press **Browse**. The folder
always ends with `Open Record`, so `D:\Apps` installs in `D:\Apps\Open
Record`; the page shows the folder before you install, with the room it
takes and the room free on that disk.

Some folders are refused, and the page says why. The installer runs with
administrator rights, so it only installs where other programs of your
account cannot change the files: a disk fixed in the computer and in NTFS,
not a network or removable drive, not a link, not Windows' folder or the
folders of the accounts (`C:\Users`), and not under a folder your account
made and can rename. The top of a disk, such as `D:\`, works; so does a
folder an administrator keeps for programs. The folder it makes gets the
permissions of `Program Files`, and so does a folder above it that it had
to make: afterwards only an administrator can add files there.

An update keeps the folder. To move Open Record, run the installer again
and choose another folder: the new installation is finished first, then
the old one is removed. Without a window, `/DIR="D:\Apps"` chooses the
folder. Not tried by hand yet: an installation in a chosen folder on a
real computer. Automated tests cover the checks and the page.

To build it yourself, see the [README](../../README.md#build).

## First recording

1. In **Production**, add a scene, then press **Add** in **Sources** and pick
   **Display**. Choose the display in the menu that opens.
2. Press **Record** (Ctrl+Shift+R) to start and again to stop.
3. Find the file in the **Library** tab, or in `Open Record`, then `Record`, in
   your Videos folder.

## Topics

| Page | What it covers |
|---|---|
| [Scenes and sources](user/scenes-and-sources.md) | Scenes, kinds of source, arranging them, filters, studio mode |
| [Audio](user/audio.md) | Inputs, mixer, effects, monitoring, routing and patchbay |
| [Recording and the library](user/recording-and-library.md) | Formats, encoder, replays (clips), screenshots |
| [Streaming](user/streaming.md) | Destinations, several channels at once, chat, virtual camera |
| [Instant Delay](instant-delay.md) | Delaying the stream, and what that can't protect |
| [Plugins](user/plugins-and-marketplace.md) | Installing `.orplugin` files, permissions, the Marketplace tab, the `or` command |
| [Hotkeys](user/hotkeys.md) | Every shortcut, and which work in the background |
| [Automation](user/automation.md) | Rules that change scenes, sources, sounds and recordings by themselves |
| [Recovery](user/recovery.md) | Recordings cut short by a crash, safe mode |
| [Appearance](user/appearance.md) | Themes, interface scale, layouts |
| [Backup and accounts](user/backup-and-accounts.md) | Moving your settings, connecting platform accounts |
| [Other settings](user/other-settings.md) | Language, notifications, canvases, privacy, updates |

## Which encoder is used

| Your graphics card | Encoder |
|---|---|
| NVIDIA, driver 570 or later | NVENC |
| AMD, Intel or another | The H.264 encoder its driver gives to Windows (tried on one AMD chip; on the Intel computers that sent a report, the processor encoded instead) |
| None of these | Windows' software H.264, then software AV1 at a reduced size |

[More about encoders](user/recording-and-library.md#which-encoder)

## The window

![The Production tab](../assets/screenshots/production.png)

The window has its own title bar with four tabs: **Production**,
**Library** ([what Open Record made](user/recording-and-library.md#the-library-tab)),
**Settings** and **Marketplace**.

**Production** is where you build scenes, watch the preview, mix the
sound, record and go live. It holds:

- the **scenes rail** on the left: the scene list, the scene collection
  button under it, and the sources of the scene you picked, in a list for
  the PC canvas and one for the Mobile canvas;
- the **preview stage** in the middle: the PC canvas (labelled
  "PC · 16:9") and the Mobile canvas ("Mobile · 9:16") side by side,
  each with the scene laid out for it;
- in the header of the stage, a switch for the preview of each canvas,
  the **Studio mode** button and the transition used (see [studio mode](user/scenes-and-sources.md#studio-mode));
- the **Audio mixer**, docked under the stage or on the right (**Dock
  below**, **Dock right**);
- the **Channels** panel on the right, one row per destination;
- the **transport bar** along the bottom: **Record** with its timer and
  **Pause**, **Go Live**, the Instant Delay control when the app runs
  one, **Replay**, **Screenshot**, **Virtual camera**, **Library**,
  **Chat**, and the resource readouts (CPU, GPU, encoder, memory, video
  memory, dropped frames, and the free disk space while recording).

<details>
<summary><strong>Layouts, separate windows and the other tabs</strong></summary>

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

**Marketplace** browses the plugins of Open Record's registry, with a
search and categories, and those you added with the `or` command. It leads
to Settings > Plugins, where a plugin is installed
([Plugins and the marketplace](user/plugins-and-marketplace.md)).

Every control of the Production tab can be reached with Tab and
Shift+Tab, shows a focus ring and a tooltip, and carries a name for
screen readers. Not checked: whether a screen reader such as Narrator
reads those names.

</details>

## Not there yet

- On Linux and macOS: the clipping features that follow a game, the icon near
  the clock and starting with the system. A virtual camera on macOS.
- Alerts for new followers and donations.
- In Instant Delay, a warning on screen when the disk runs low
  ([Instant Delay](instant-delay.md#not-in-the-app)).
