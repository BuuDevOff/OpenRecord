# Automation

Part of the [Open Record user guide](../user-guide.md).

**Settings > Automation** holds **rules**. A rule says: IF this happens, THEN do
that, ELSE do something else. Rules also run while the window is hidden.

## Make a rule

**New rule** opens the editor.

- **IF**: add conditions and choose how they are joined: all of them (AND), at
  least one (OR) or none (NOT). A group in a group joins its own. Beside each
  condition the page says if it is met now, before the rule is saved.
- **THEN**: the steps, done one after another when the conditions become met.
- **ELSE**: the steps when they stop being met. It can stay empty.
- **Not** turns a condition round. **For at least** asks that it lasted that many
  seconds.

A rule without a condition is a **macro**: it runs when you press **Run**, or from
another rule.

| Condition | Met |
|---|---|
| Scene on air | while the scene is on air on that canvas |
| Stream, Recording | while the stream is live, reconnecting or has a channel that stopped; while the main recording runs or is paused; those of sources do not count |
| Source on air, Source shown in its scene | while the source is visible, on air or not |
| Sound level | while an input, a bus or a track is above or below a level. Below -40 dB for 3 seconds is a silence |
| Window in front | while a window of the program is in front, or one whose title contains a text |
| Program is running | while it runs |
| Program starts, Program ends | at that moment. The other conditions are read then: if they are not met, ELSE runs |
| Time of day, Date | between two times on the days you choose, or between two dates |
| Variable | while its value is, is more than or is less than another |

| Step | Does |
|---|---|
| Change scene | puts a scene on air, with the transition of the canvas. In studio mode the Preview stays as it is |
| Show or hide a source | also on air, in studio mode |
| Turn a filter on or off, Set a filter | the second gives back the settings the filter had when you chose it |
| Set a volume, Mute or unmute | on an input, a bus or a track |
| Start recording, Stop recording, Save a clip | as the buttons do |
| Wait | before the next step, up to a day |
| Run another rule | its THEN steps if its conditions are met, else its ELSE steps |
| Set a variable, Add to a variable | for counters and modes |

No step starts a stream: you do that yourself.

A rule waits for a **change**. With **Also check at the start** it runs once as Open
Record starts, or as you turn the rule on. **Least time between two runs** keeps a rule
from running too often: what is true at the end of that time counts.

## Good to know

- Give several rules the same **group** to turn them on and off together.
- **Last runs** says when each rule ran, why, and at which step it stopped if something
  was missing. It is kept until you close Open Record.
- A rule that runs without end is turned off and a notification says so.
- Rules that name a scene belong to its scene collection. They rest while another one is
  open.
- What a rule changes is not in **Undo**.
- After a start in [safe mode](recovery.md) no rule runs by itself.
- **Export** writes all the rules in one file, with the names of the programs, scenes,
  sources and sounds they use. **Import** adds those of a file. They are off until you turn
  them on.

## Limits

- Conditions on programs and windows work on Windows only.
- A program without a window is seen up to 5 seconds after it starts or ends.
- For an app of the Microsoft Store, use the title of its window: its program is one of
  Windows.
