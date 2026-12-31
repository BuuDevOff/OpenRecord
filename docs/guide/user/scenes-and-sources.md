# Scenes and sources

Part of the [Open Record user guide](../user-guide.md).

A **scene** is a picture made of items: each item shows a **source** (a
display, a window, a camera, an image, a text and so on) at a place on
the canvas. A **scene collection** is a set of scenes kept in one file.

## Scene collections

The button under the scene list (its name reads "Scene collection:"
followed by the collection's name) opens the collection menu:

- **New collection**, **Duplicate collection**, **Rename collection…**
  and **Remove collection…**. Removing asks first; the collection's file
  is kept aside, not deleted.
- **Import collection…** and **Export collection…** read and write a
  collection file.

**Import collection…** and **Import scenes…** also read a scene collection of
OBS Studio. On Windows it is in `%APPDATA%\obs-studio\basic\scenes`. Scenes,
groups, sources and their place are brought, with the chroma key, colour, mask
and crop filters. What is not: sounds, which are set in the mixer, fonts,
transitions, scripts and the sources of plugins. The app then names what you
have to choose again, such as a window it did not find. The scene collections of
Streamlabs Desktop (`%APPDATA%\slobs-client\SceneCollections`) are read too, but
this was not tried on a real file yet.

After an import from one of these programs, the **Import report** lists each
scene, group, source and filter of the file with what became of it:

- **Compatible**: brought as it was.
- **Converted**: the same result by another way, such as a crop filter that
  becomes the crop of the item.
- **Partly brought**: something was lost, and the report says what, such as the
  font of a text.
- **Plugin needed**: a plugin of the Marketplace is made for it. **See in the
  Marketplace** opens its page. Nothing is installed until you have seen what the
  plugin asks for and accepted it. You then add it to your scenes yourself.
- **Not supported**: left out, with the reason. A kind that Open Record does not
  know is shown with its own identifier.

The choice above the list shows one state alone. Keyboard shortcuts, transitions
and scripts are not imported; the report names those it finds in a file of OBS
Studio. The file is only read, never changed. **Settings > Advanced > From another
program** shows the last report again until you close the app.

After an import, the app names the sources whose files are not on this
computer: choose each file again in the source's menu. A file on a server
(a path that starts with `\\`) is not looked for.

An exported collection, and the file of **Export scenes…**, hold the
addresses of browser sources and network streams as you typed them,
private tokens included. Remove those sources from a copy before you share
the file, or give it only to someone who may have the addresses.

Each collection is saved in its own file in the `scene-collections`
folder of your settings folder. The first time the app starts with a
`scenes.json` left by an older build, that file is copied into the
collection library and left in place.

## Scenes

In the scene list you can add, rename (F2), duplicate, move (Alt+Up,
Alt+Down) and remove scenes (Delete, after a question). A scene's menu
(right click, Shift+F10 or the Menu key) has the same commands. In the
scene list's header, **Add** adds a scene and the icon button beside it
(named "More scene actions" for screen readers) opens a menu with **Import scenes…**, **Export scenes…**, **Undo** and **Redo**.

Picking a scene makes it the **active scene**: the preview draws it and
you edit it. Outside studio mode, the active scene is also what Record,
Go Live and the virtual camera show.

## Adding a source

With a Mobile canvas on in the settings, the Sources panel has two lists,
**PC** then **Mobile**, and three buttons:

- **Add everywhere** adds to both canvases;
- the **Add** button of a list adds to that canvas only. Its menu first
  offers the sources that only the other canvas shows (**Already on PC**
  or **Already on Mobile**).

Without a Mobile canvas there is one list and one **Add** button. Each menu
lists the kinds of source, then, under **Scene**, the other scenes of the collection,
which can be placed in the current one as a **Nested scene** (a scene
cannot contain itself, and scenes nest only so deep). Last, under **Already in
this collection**, come the sources you have, to show one of them again
([Using a source several times](#using-a-source-several-times)). A source that needs
a choice (a display, a window, a file, an address) opens its menu as soon
as it is added, and a text or a network stream opens the field to type in;
Esc leaves it for later.

What each kind does in this build:

| Kind | Shown | How you set it |
|------|-------|----------------|
| **Display** | Preview, Record, Go Live | Its menu lists the displays and shows or hides the cursor. **Display and area…** opens a picker where you choose the whole display or a part of it; only that part is shown. |
| **Window** | Preview, Record, Go Live | Its menu lists the open windows, after **Full-screen game**, which follows the program covering a whole display, whatever it is, and shows nothing once it closes. Tried by the owner with FiveM, Counter-Strike 2, Valorant and Garry's Mod. Needs Windows.Graphics.Capture; a system without it captures displays only. A window that protects its content shows black ("Protected"), and one that asks to be left out shows nothing ("Excluded"). |
| **Video device** | Preview, Record, Go Live | A camera or capture card. Its menu lists the devices, then **Format** with **Automatic** or one of the device's modes, and **Read the formats again** for a device moved to another port while no scene showed it. If camera access is off in the Windows privacy settings, the source says so. A device runs in one format at a time: a second source that asks for another one shows the running picture and says in which format it is. A webcam was seen in a recording; no capture card was tried. |
| **Image** | Preview, Record, Go Live | **Choose image…** opens the file dialog. PNG and BMP have been tried; JPEG, GIF and WebP are accepted. |
| **Slideshow** | Preview, Record, Go Live | **Choose images…** or **Choose folder…**, a **Duration** per image, a **Transition** (**Cut** or **Fade**), **At the end** (**Loop** or **Stop**) and **Shuffle**. |
| **Video file** | Preview, Record, Go Live, with its sound | **Choose video…**, **Pause** or **Play**, **At the end** and **When shown** (**Restart** or **Resume**). Read through Windows Media Foundation. Its sound plays through an input of its own in the mixer, in time with the picture. |
| **Media playlist** | Preview, Record, Go Live, with its sound | **Add videos…**, **Play** or **Pause**, **Previous**, **At the end**, **Order** (**In order** or **Shuffled**), **When shown**, and commands that move or remove the video playing. |
| **Audio file** | Heard, not drawn | **Choose audio file…**, **At the end** and **When shown** (**Restart** or **Play on**). Each audio file source gets an input in the mixer, sent to the Master bus, and is heard while the active scene shows it. |
| **Network stream** | Preview, Record, Go Live, the virtual camera; picture only | **Type the address…** opens a field on the source's row for an `http` or `https` address: a live MPEG transport stream or fragmented MP4, or a video file. Its menu and the source list show the server only. A stream that ends is opened again by itself. HLS, DASH, RTSP, SRT and RTMP are not read. |
| **Color** | Preview, Record, Go Live | A solid colour of a chosen size. |
| **Text** | Preview, Record, Go Live | **Edit text…**, alignment, size, colour and outline, drawn with the system's fonts. |
| **Browser** | Preview, Record, Go Live; Windows only | A web page drawn as a transparent layer, such as an alert or goal overlay. See below. |
| **Chat widget** | Preview, Record, Go Live | The messages of the chats you joined by opening the chat drawer; adding the widget joins none, so it is empty until then. Its menu sets the font, the text size and colour, the background, the space between messages and the inner margin, names in platform colours, badges, how messages come in and go (**Animation**), how long they stay, how many show and from which platforms, and with **On a mobile canvas** a place of its own on canvases taller than wide. |
| **Alert widget** | Preview, Record, Go Live | Its menu sets which alerts it shows, the accent colour, the inner margin, the animation and how long each alert stays. **Test alerts** queue a test alert on it: if you are recording or live, the recording and your viewers see it too. A widget nothing shows takes none. **Skip the alert shown** and **Clear the alerts waiting** act everywhere at once. It also shows the subscriptions, gifts, raids and cheers of the Twitch chats you joined, and the paid messages and memberships of the YouTube ones, while its scene is shown; not tried with a real channel. |
| **Plugin** | Preview, Record, Go Live | The pictures or the text of an installed plugin. Pick the plugin in the item's menu, which lists the installed ones that provide a video source. It is shown while it is turned on in **Settings > Plugins**; otherwise the source's status says so. A text is drawn white with a dark outline; scale the item to change its size. See [Plugins](plugins-and-marketplace.md). |

**The virtual camera** draws every kind of source Record and Go Live
draw. It plays video files and playlists on its own: a video starts there
when an application starts watching the camera, so it can be at another
moment than in the recording. A source that is slow to open appears once
it is ready; the camera goes on meanwhile.

The source tree shows a status badge for each source: **Open** (drawn),
**Waiting** (no picture yet), **Protected**, **Excluded**, **Unplugged**,
**Lost** or **Not shown**, with the reason in its tooltip. A lost source
offers **Reconnect**.

**When a file is not heard**, its item's menu says why: it has no sound,
this computer has no decoder for it, or it is missing or cannot be read. In
a playlist, the line names the video. Open Record knows it once the file
was played. A video is heard while a view shows it: what is recorded or
streamed first, then the virtual camera, then the preview. If you record
several canvases, the sound follows the canvas started first.

### Browser sources

A browser source's menu has **Web address…** (`http` or `https`),
**Choose a local page…**, **Size…**, **Pictures per second**, **Custom
style sheet…** and **Reload the page**. The address is typed on the
source's row; the lists then show the site only, since such addresses
often hold a private token.

- The page is drawn in a process of its own that runs only while the
  source is shown, by what your computer has: the Microsoft Edge WebView2
  Runtime on Windows, WebKit on macOS, and Chromium, Google Chrome,
  Microsoft Edge, Brave or Vivaldi on Linux. If none is there, the source
  says so; Open Record does not install one. A browser installed as a
  Flatpak is not found.
- Your own browser's history, cookies and passwords are not used.
- **The page is muted**: its sound is not recorded, streamed or heard.
- The page cannot open windows, download files, use the camera or the
  microphone, or be clicked. It keeps nothing: each time it opens, it
  starts without cookies.
- A local page can read the other files of its folder: give each overlay
  a folder of its own.
- **All browser sources** turns every one of them off at once, until you
  turn it on again. A safe start leaves them off.

This has not been tried with real overlays yet.

## PC and Mobile lists

At first the Mobile canvas follows the PC one: its list shows the same
sources, and what you change on PC changes there too. The first change made
for Mobile, or the first source added everywhere, gives the scene a Mobile
list of its own. From then on each list has its order, its groups, and what
is shown, locked and selected. **Undo** takes a change back, that first one
too.

Under each source, a line says where it is: **PC and Mobile**, **PC only**
or **Mobile only**. The **⋯** button of a row, or a right click, opens its
menu, which has:

- **Put on Mobile too** (or **on PC too**): shows the source on the other
  canvas as well. The source is opened once for both;
- **Keep on PC only** (or **on Mobile only**): takes it off the other
  canvas;
- **Remove from PC…** (or **from Mobile…**): takes it off this canvas,
  after a question. The other one keeps it.

The settings of a source, such as its text or its camera, are the same on
both canvases. In studio mode the Mobile list is that of the scene prepared
for the Mobile canvas.

## Using a source several times

One camera can be shown whole and, beside it, close on your face. Each of them
is an **instance** of the same source. The source is opened once, however many
there are.

To add one, choose the source under **Already in this collection** in an **Add**
menu, or **Duplicate as an instance** in the menu of the item. An instance has its
own place, size, rotation, crop, opacity, blend mode, filters and mask, and can be
on one canvas or both. The settings of the source, such as its camera, its text or
its file, are the same for all.

From two on, the line under the source says **used in 2 places**. The same source
on PC and on Mobile counts for one place in its scene. Removing an instance keeps
the others; the question says how many are left. The source leaves the
collection with the last one.

## Organising items

Items can be grouped and ungrouped, shown or hidden (Ctrl+Shift+H),
locked (Ctrl+L), renamed (F2), duplicated, moved up or down the stack
(Alt+Up, Alt+Down), and removed after a question (Delete). Removing an
item also removes its source when nothing else shows it. Shift+F10 or
the Menu key opens the menu of the focused row. Every edit can be undone
with Ctrl+Z and redone with Ctrl+Y or Ctrl+Shift+Z.

**To another scene.** **Copy** in an item's menu, then **Paste** in the
menu of another scene, or in the menu of an **Add** button for the canvas
shown. Pasting in another scene places the copy in its PC list. It copies all
the selected items when the item is one of them. The copy shows the same
source, so a camera stays opened once, and has its own place and filters.
**Copy filters** and **Paste filters** give a source the filters of
another, in place of its own. What you copied is forgotten when you open
another collection.

## Arranging items on the canvas

The PC canvas and the Mobile canvas are arranged the same way. What you do on
one leaves the other as it is, except that the Mobile canvas follows the PC one
until its first change ([PC and Mobile lists](#pc-and-mobile-lists)). The canvas
with the selected item has a coloured edge, and the header of the preview, when
it has room, says what a drag does there. On either canvas:

- click an item to select it, in its list too (a click on an empty part
  selects nothing), drag it to move it, and use the eight
  handles to resize it (the corners keep the shape; hold Shift to free
  it); Alt-drag on an edge crops it. Each drag is one undo step, and Esc
  during a drag cancels it;
- the knob above a selected item rotates it (hold Shift for 15-degree
  steps);
- items snap to the canvas edges, to each other and, while shown, to the
  action-safe and title-safe areas, with guides. The canvas menu (right
  click on an empty part) has **Show safe areas** and **Hide safe
  areas**;
- the arrow keys move the selected item by one pixel, Shift+arrow by
  ten, and Delete removes it from that canvas, after a question;
- with several items selected, dragging one moves them all and the arrow
  keys move them all. Locked items stay where they are.

The item's menu (right click, Shift+F10 or the Menu key) has a
**Transform** section: **Edit transform…** (Ctrl+E), **Fit to canvas**
(Ctrl+F), **Fill the canvas**, **Stretch to canvas**, **Center** and
**Reset transform** (Ctrl+R). Fit shows the whole source; Fill covers the
canvas and lets the edges pass outside it. They use the canvas of the list
the item is in: 1920 × 1080 for PC, 1080 × 1920 for Mobile.

**Blurred background.** In the menu of a source, it fills what the source
leaves empty of its canvas with the source's own picture, enlarged and
blurred: above and below a wide game on the Mobile canvas, at the sides of
a tall video on the PC one. It follows the picture, its crop and its
filters. Choose it again to turn it off. It changes nothing when the source
already covers its canvas. A group or a nested scene has none: turn it on for
the sources inside.

**The transform editor.** **Edit transform…** opens the **Transform**
panel for the items selected, on the PC canvas or on the Mobile one: with both
on, its title says which. The numbers are in the pixels of that canvas. The panel
stands at the right of the window and can cover part of the Mobile canvas. For
one item it shows
**Position**, **Size**, **Rotation**, **Alignment of the position**,
**Crop**, **Bounds** (**None**, **Stretch**, **Fit**, **Fill**, **Fit
width**, **Fit height**) with their size and alignment, **Align on the
canvas**, and **Reset**. For several items it shows their overall
position and size and **Align with each other** (**Left edges**,
**Centers**, **Right edges**, **Top edges**, **Middles**, **Bottom
edges**). A typed value takes effect with Enter, and each change is one
undo step.

**Scale filter.** How a source is drawn at another size than its own,
for each item that shows a source. The transform editor lists the
choices, for one item or for all those selected, hidden ones too;
**Scale filter** in the item's menu shows the one in use and moves to the
next:

- **Automatic** suits most sources: smooth when enlarged, averaged when
  reduced;
- **Nearest** keeps hard pixels, for pixel art and old games;
- **Bilinear** is smooth and light;
- **Bicubic** is sharper than Bilinear in an enlargement;
- **Area** averages at any size and angle, for a source drawn much
  smaller, turned or not.

It is saved with the scene, and Record, Go Live and the previews draw it.
A preview samples at its own size, so a fine difference shows best in a
recording.

**Blend modes and filters.** Alt+Enter on a selected item opens the
**source inspector**: the item's **Blend mode** (**Normal**, **Add**,
**Multiply**, **Screen**), its **Opacity**, from 0 to 100 %, and its filters,
in the order they apply. The opacity needs no filter. A drag of its slider is one
undo step, and a double click puts it back to 100 %. Set for the Mobile canvas, it
leaves the PC one as it is. A group or a nested scene has none: set it on the
sources inside.
**Add color correction** (brightness, contrast, saturation, gamma, hue
shift, and an **Opacity** on top of that of the item), **Add chroma key** (key colour, similarity, smoothness, spill
reduction) and **Add image mask** (an image, its **Alpha** or **Luma**
channel, and invert). Each filter has its own switch and can be moved up
or down or removed. Esc closes the inspector.

The preview runs only while the canvas can be seen; recordings and
streams do not depend on it. Settings > Appearance > Display sets the
**Preview quality** (Full, Balanced or Low draws it at full,
three-quarter or half size).

Not checked on screen: arranging on the Mobile canvas, the rotation knob, the
safe areas, the transform editor and the source inspector were tested without opening a window.

### Animating an item

Open the inspector of the item and press **Animate this item**. The animation has
keys: at each, the item is so many pixels away from its place, turned, smaller or
larger, more or less transparent. It always ends at the place the item has in the
scene. **Add a key** adds one after the key chosen, **Play now** plays the
animation. It also plays when its scene starts to show, unless you turn that off.

## Studio mode

![Studio mode: the Preview on the left, the Program on the right](../../assets/screenshots/studio-mode.png)

Studio mode lets you prepare the next scene while another one is on air.

1. Press **Studio mode** in the header of the preview (Ctrl+Shift+S). In a
   narrow window the button is an icon alone.
2. The stage now shows the **Preview** (the scene you edit) and, beside
   it, the **Program** (what is on air), each with the PC canvas and the
   Mobile canvas. The commands of studio mode are in a row under them.
3. Pick a scene in the scene list: it becomes the Preview. Edits you
   make to the Preview stay off the Program until a transition.
4. Press **Transition** (Ctrl+Shift+T) to send the Preview to the
   Program, or **Swap** (Ctrl+Shift+X) to exchange them.
5. The canvas choice beside them (Ctrl+Shift+K) sets which canvases a
   Transition acts on: **Both canvases**, **PC** or **Mobile**.
6. Turn **Studio mode** off when you are done. What is on air stays on
   air, and the stage shows the PC canvas's Program again. From then on
   a picked scene goes on air on both canvases.

Record, Go Live and the virtual camera show the Program, so what studio
mode puts on air is what gets recorded and streamed: the PC canvas's
Program, and the Mobile canvas's Program for a Mobile recording or a
destination streamed from the Mobile canvas. Studio
mode, its Preview and Program, the transitions and the preview switches
are kept in `studio.json` and put back at the next start.

### Choosing the transition

The **Transition: Fade, 300 ms** button in the header of the preview says
how the Program changes, and opens the settings over the canvases. In studio
mode it stands beside **Transition**. A press elsewhere closes the settings.
They also apply outside studio mode, when you pick a scene.

| Setting | Values |
|---------|--------|
| **Canvases these settings are for** | **Both canvases**, **PC** or **Mobile**: each canvas can have its own transition |
| **Kind of transition** | **Cut**, **Fade**, **Wipe**, **Motion** or **Stinger** |
| **Duration in milliseconds** (fade, wipe) | 50 to 20 000 |
| **Where the wipe goes** | **To the left**, **To the right**, **Upwards** or **Downwards** |
| **Choose folder…** (stinger) | The folder of the stinger's images, one per frame, played in the order of their names; use PNG for transparency |
| **Images per second** (stinger) | 24, 25, 30, 50 or 60 |
| **Cut point in milliseconds** (stinger) | When the new scene replaces the old one; halfway until you change it |

With the keyboard, Tab reaches each setting, the arrow keys move in a
choice or change a number by 50 ms (500 with Shift), Enter takes a typed
number, and Escape puts it back or closes the settings.

A stinger is read again at each start. If its folder is gone, the change
is drawn as a cut and a line under the preview says why; the folder stays chosen.
Once the folder is back, choose another kind and then **Stinger** again
to read it.

### Moving the sources from one scene to the next

**Motion** moves each source that both scenes show from its place in the old
scene to its place in the new one: position, size, rotation, crop and opacity.
When a source is there several times, give the items the same name in both
scenes to say which goes where.

| Setting | What it does |
|---|---|
| **Ready to use** | **Smooth**, **Quick**, **Spring** or **Push**: fills the settings below |
| **Duration** and **Delay in milliseconds** | How long the sources move, and how long nothing moves first |
| **Speed** | **Even**, **Slow start**, **Slow end**, **Slow start and end**, or **My curve**: the two points of a cubic Bezier curve, such as `0.4 0 0.2 1` |
| **Rotation** | **Shorter way**, **Clockwise** or **Counterclockwise** |
| **Sources of the new scene only come**, **Sources of the old scene only go** | By fading, by a side of the canvas, or by their size |

Choose another scene while the sources move, or the one you left: they go on
from where they are. Two sources that overlap and change order do so half way.

### A transition for two scenes

Choose a scene in **From the scene** and another in **To the scene**: the
settings are then for that change alone, in that direction. **Use the canvas's**
gives it back. A stinger cannot be chosen for two scenes.

### How smooth a preview is

A preview shows as many pictures a second as its canvas is recorded at,
the **Frame rate** of **Settings > Video**, and follows a change at once.
It never draws more than the display its own window is on can show: with a
canvas at 144, the preview runs at 60 on a 60 Hz display, and at 144 once
you move the window to a 144 Hz one. A projector follows the display it is
on. A window across two displays counts on the one that holds most of it.
While the computer is overloaded a preview may skip pictures, because the
recording comes first. Recordings and streams keep their own rate whatever
the display.

### Turning a preview off

The preview stage draws both canvases: the scene you prepare, laid out
for each. In its header, the eye **PC** turns off the PC canvas's
previews, and the eye **Mobile** the Mobile canvas's; in studio mode the
second one stands in the header of the Program. A preview turned off draws
nothing and captures nothing. Recordings, streams and the virtual camera
go on. The Mobile canvas draws nothing either while **Settings > Video**
has no Mobile canvas on.

Not checked by hand: a recording or a stream made in studio mode.

## Fullscreen projectors

A projector shows one picture alone on a display, edge to edge: a second
screen for a presenter, or the input of a capture card.

1. Press the full screen button in the header of the Preview.
2. Pick a display under **Preview** (the scene you edit) or under the
   **Program** of a canvas (what goes out). A scene's own menu lists the
   displays too, to show that scene whichever one is on air.
3. Press Escape on the projector to close it, or pick the same display
   again in the menu.

A display shows one projector at a time. A projector closes by itself,
and a notification says why, when its display is unplugged, its canvas is
turned off or its scene is removed. Projectors close with the app and do
not come back at the next start. The mouse pointer stays visible over
them.

Not checked by hand: projectors have only been tested without a display.

## Layers over all scenes

A layer shows one of your scenes in front of all the others: a logo, a webcam, a
chat, alerts. It stays there when the scene changes.

- In the menu of a scene, choose **Show over all scenes**. Or in the **⋯** menu of the
  Scenes panel, choose **Add a layer over all scenes**, then a scene or **New empty
  scene**. The layers are then listed under the scenes, the front one first.
- The eye shows or hides a layer. It comes and goes by its own cut, fade or slide.
- The arrow opens its settings: transition, PC and Mobile canvas, recording, stream,
  and the scenes it is not drawn over.
- **Open its scene** arranges what the layer shows. Outside studio mode, this puts
  that scene on air, so use studio mode while you are live.
- On the Hotkeys page, you can give keys to the first nine layers of the list.

To record without your overlays while you stream with them, turn **Recording** off
in the settings of the layer before you start recording. While you record and stream
together, the picture is then composed and encoded a second time. The previews, the
virtual camera and the clips show what the stream shows.

In studio mode, the eye acts on air at once. Every other change waits for the next
transition.

During a transition between two scenes:

- A layer that is over both scenes does not move, whatever the transition. A stinger
  passes under it.
- A layer that is over one of the two only comes or goes with that scene. In a
  Motion transition it fades as the motion goes.

Limits:

- There are 16 layers at most, and a scene is a layer once. Shortcuts exist for the
  first nine of the list.
- A layer is not drawn over its own scene, and the preview of a single scene shows
  that scene alone.
- An item animation set to **Play when the scene starts** does not play when you
  show a layer. **Play now** plays it in the layer.
- Changing **Recording** or **Stream** of a layer while you record applies to the
  next recording.
- An older version of OpenRecord does not open a scene file saved by this one.
- Not checked by hand: layers have only been tested without a window, on the
  pictures the program composes.
