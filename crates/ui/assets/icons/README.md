# Interface icons

Small icons of the Open Record UI, drawn by hand for this project on a
16-unit grid: 1.5-unit round strokes, or filled shapes for `more`,
`grip`, `record`, `stop`, `pause`, `play` and `star`. Nothing was downloaded or copied.
`crates/ui/src/assets.rs` compiles them in, and
`crates/ui/src/components/icon.rs` draws them in the current text
colour. Each file is a single `<svg>` with a `0 0 16 16` view box, no
link, script or embedded image, and at most 1 KiB (checked by the
`assets` tests).

| File | Meaning |
|---|---|
| `eye.svg` | an item that is shown |
| `eye-off.svg` | an item that is hidden |
| `lock.svg` | an item whose transform is locked |
| `lock-open.svg` | an item that is not locked |
| `chevron.svg` | a group that can be expanded (turned 90° when it is) |
| `chevron-back.svg` | the cards before, in a row |
| `more.svg` | a menu of more actions |
| `record.svg` | start recording |
| `stop.svg` | stop recording or streaming |
| `pause.svg` | pause a recording |
| `play.svg` | resume a paused recording |
| `live.svg` | go live, or a channel that is live |
| `branch.svg` | rules that act by themselves |
| `replay.svg` | save the replay buffer |
| `screenshot.svg` | take a screenshot |
| `mic.svg` | a microphone |
| `mic-off.svg` | a muted microphone |
| `headphones.svg` | a source the user listens to |
| `speaker.svg` | an output or desktop audio |
| `speaker-off.svg` | a muted output |
| `settings.svg` | settings |
| `plus.svg` | add an item |
| `minus.svg` | zoom out |
| `tidy.svg` | place the boxes of the patchbay in columns |
| `close.svg` | close or remove |
| `check.svg` | done, or a chosen option |
| `warning.svg` | a warning |
| `info.svg` | information |
| `fullscreen.svg` | show full screen |
| `exit-fullscreen.svg` | leave full screen |
| `sidebar-left.svg` | show or hide the left rail |
| `sidebar-right.svg` | show or hide the right rail |
| `mixer.svg` | the audio mixer |
| `grip.svg` | a handle to drag a row or panel |
| `layout.svg` | the workspace layout |
| `detach.svg` | open a panel in its own window |
| `attach.svg` | bring a panel back to the main window |
| `search.svg` | search |
| `palette.svg` | colours and themes |
| `keyboard.svg` | keyboard shortcuts |
| `user.svg` | an account |
| `chip.svg` | the encoder |
| `clock.svg` | a delay |
| `monitor.svg` | video |
| `camera.svg` | the virtual camera |
| `puzzle.svg` | plugins |
| `lifebuoy.svg` | recovery |
| `terminal.svg` | advanced settings |
| `shield.svg` | privacy |
| `download.svg` | updates |
| `star.svg` | a favourite |
| `chat.svg` | the chat |
| `send.svg` | send a message |
| `smile.svg` | choose an emoji |
| `filter.svg` | filter a list |
| `pin.svg` | keep a panel open |

Licence: the project's own licence.
