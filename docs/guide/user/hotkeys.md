# Hotkeys

Part of the [Open Record user guide](../user-guide.md).

Settings > Hotkeys lists every shortcut. The keys below are the defaults
on Windows (Cmd instead of Ctrl on macOS for the Production tab).

## The Production tab

Anywhere in the Production tab. These can be changed on the Hotkeys
page: press **Change**, then the new keys (Escape cancels). A key already
taken is refused with the name of the action that holds it. **Reset**
appears beside a changed row and gives it its default keys back, and
**Reset all** gives every shortcut its default keys back.

| Keys | Action |
|------|--------|
| Ctrl+Shift+C | Open or close the chat |
| Ctrl+Shift+P | Open or close the performance panel |
| Ctrl+Shift+M | Collapse or expand the mixer |
| Esc | Close the open panel, or leave preview only |
| Ctrl+Shift+F | Show the preview alone, or the whole tab |
| Ctrl+Shift+R | Start recording, or stop it |
| F8 | Save a clip of the last moments, as **Replay** does |
| Shift+F8, Ctrl+F8, Alt+F8 | Save a shorter clip: 15, 30 or 60 seconds, set in Settings > Recording |
| Ctrl+Shift+S | Turn studio mode on or off |
| Ctrl+Shift+T | Send the Preview to the Program in studio mode |
| Ctrl+Shift+X | Swap the Preview and the Program in studio mode |
| Ctrl+Shift+K | Choose the canvases a Transition acts on: both, PC or Mobile |
| Ctrl+Shift+L | Open or close the recordings library |
| Ctrl+Shift+D | Turn the last Instant Delay used on |
| Ctrl+Shift+O | Turn Instant Delay off |
| Ctrl+Shift+I | Raise the delay to the next built-in preset |
| Ctrl+Shift+J | Lower the delay to the next built-in preset |
| Ctrl+Shift+A | Apply the next of your delay presets |
| Ctrl+Shift+E | Emergency protection: hold back what is captured from now on |
| Ctrl+Shift+G | Return to live from Instant Delay |
| Ctrl+Shift+F9 | Hide the inputs from plugins, or show them again |
| None until you give some | **Show scene 1 of the list** to **Show scene 9 of the list**: show the scene at that place in the scene list, or prepare it in studio mode |

A plugin can offer actions, such as starting a countdown. While it runs,
**Plugin actions** at the end of the page lists them. None has a shortcut until
you press **Change** and give it one; it then works in every program. The menu
of the plugin's source has a button for each. A plugin that is off keeps the
shortcuts you gave, and leaves their keys to other programs.

Ctrl+Shift+N opens and closes the notifications anywhere in the window. It
cannot be changed, and it is refused to every other shortcut.

If you had already given Ctrl+Shift+J to another action or to a delay preset,
it stays there: lowering the delay then takes the first free one of
Ctrl+Shift+U, Ctrl+Shift+B, Ctrl+Shift+Y and F7. In the same way, F8 stays with what you had given it
to: Save clip then takes the first free one of F10, F7, Ctrl+Shift+H and
Ctrl+Shift+Y.

Ctrl+Shift+F9 works with any program in front as soon as a plugin sees your keys,
whatever its **In background** switch says: see
[Plugins](plugins-and-marketplace.md#plugins-that-show-your-keys).

The Instant Delay shortcuts act only when the app runs an Instant Delay,
for all the channels at once. What cannot be done now is refused in words: see
[Instant Delay](../instant-delay.md#what-the-app-does-today).

## Shortcuts that work in the background

Record, Save clip, the studio commands (studio mode, Transition, Swap and the
canvas choice), the nine scene shortcuts and the seven Instant Delay
shortcuts have an **In background** switch on the Hotkeys page. When it is
on, the shortcut works while Open Record is behind other windows. An Instant Delay
shortcut that lowers the protection a lot, or that the delay refuses,
changes nothing from the background: the delay panel waits open on the
question or the reason when you come back. If Windows or another program already holds those keys, the
page says so and the shortcut works only while Open Record is in front;
choose other keys then. The switches are saved. Not checked for this
guide with another program holding the keys.

## The scenes rail

While the scenes rail has the focus. Every key below but Esc can be
changed on the Hotkeys page, as in the Production tab, and the change is
followed wherever the shortcut works: in the rail, on the preview, in its
menus and in the transform editor.

| Keys | Action |
|------|--------|
| Ctrl+Z | Undo the last scene edit |
| Ctrl+Y or Ctrl+Shift+Z | Redo the edit undone last |
| F2 | Rename the focused scene or source |
| Delete | Remove the focused scene or the selected sources, after a question |
| Shift+F10 or Menu | Open the menu of the focused row |
| Alt+Up, Alt+Down | Move the focused scene or source up or down a row |
| Esc | Close the menu, the rename field or the removal question |
| Ctrl+Shift+H | Show or hide the focused source |
| Ctrl+L | Lock or unlock the focused source |
| Ctrl+F | Fit the focused source to the canvas |
| Ctrl+R | Reset the focused source's position, size, rotation and crop |
| Ctrl+E | Open or close the transform editor |
| Alt+Enter | Open the source inspector of the selected item |

Duplicate has no keys on Windows (Ctrl+D means delete there) until you
give it some on the Hotkeys page.

## The preview

After a click on the PC or the Mobile canvas. The keys act on the canvas where
something is selected. The eight keys that move the
selected item have rows of their own on the Hotkeys page; the others
follow the scenes rail's rows, except Esc:

| Keys | Action |
|------|--------|
| Arrow keys | Move the selected item by one pixel |
| Shift+Arrow keys | Move the selected item by ten pixels |
| Ctrl+Z | Undo the last scene edit |
| Ctrl+Y or Ctrl+Shift+Z | Redo the edit undone last |
| Esc | Stop a drag and undo it |
| Shift+F10 or Menu | Open the menu of the selected item, or of the canvas |
| Ctrl+Shift+H | Show or hide the selected item |
| Ctrl+L | Lock or unlock the selected item |
| Ctrl+F | Fit the selected item to the canvas |
| Ctrl+R | Reset the selected item's position, size, rotation and crop |
| Delete | Remove the selected items from their canvas, after a question |

**Ctrl+E** (the item menu shows it beside **Edit transform…**) and
**Alt+Enter** work here too
([Scenes and sources](scenes-and-sources.md#arranging-items-on-the-canvas)).

## Text fields, sliders and Settings

- Text fields: Ctrl+arrows move by word; Ctrl+A, C, X and V select,
  copy, cut and paste; Enter confirms, Escape cancels. Stream keys are
  never copied or cut.
- Sliders: arrows move by 1 %, Page Up and Page Down by 10 %, Home and
  End to the ends.
- Settings: Ctrl+F searches the settings, Up and Down pick a result and
  Enter opens it; Up and Down change page in the list; Tab and Shift+Tab
  move between controls.

The keys of these controls, the mixer's, Esc and the keys that move
through a list cannot be changed. Those of the scenes rail and of the
preview work only while Open Record is in front.
