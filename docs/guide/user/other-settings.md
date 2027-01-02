# Other settings

Part of the [Open Record user guide](../user-guide.md).

The pages not covered by the other topics: General, Video, Advanced,
Privacy and Updates. Settings are saved as versioned JSON files in your
settings folder, `%LOCALAPPDATA%\OpenRecord` on Windows. A file that
cannot be read is moved aside and the defaults are used; a file written
by a newer build is left untouched. Stream keys and sign-ins are only in
the system's credential store.

## General

- **Language**: **Interface language** offers **System**, English,
  Français, Português (Brasil), Español, Deutsch and Русский. System follows
  the display language of Windows, whatever its region: a system in the
  Portuguese of Portugal gets the one of Brazil. It uses English when that
  language is not offered. Your choice applies at once and is saved for the
  next start. The command-line tool `or` speaks English only.
- **At startup**: the switch that looks for a newer version when Open
  Record starts (not shown in a build that never looks). Whether it also
  looks for recordings cut short is on the [Recovery](recovery.md) page.
- **Notifications**: **Show system notifications** lets Windows tell you,
  while Open Record is not in front, that a replay was saved, a
  recording was converted, a live channel dropped, a sound device went
  missing while you record or stream, or a recording stopped by itself,
  and why. A copy that was not installed with Open Record's
  setup, or with notifications off in Windows, shows them in the window
  only, and the page says so.

## Video

**Canvases** sets the canvases of your production: **PC only**, **Mobile
only**, **PC and Mobile** or **Custom**, each with its **Width**,
**Height** (128 to 8192 px, even) and **Frame rate** (1 to 240, such as
30 or 59.94). In Custom you can **Add canvas**, turn canvases on and off
and remove them; **Apply** saves, **Use defaults** goes back. Another size
does not move your sources: what you arranged on the preview is drawn
larger or smaller. A canvas that is not 16:9 or 9:16 has room left on the
right or at the bottom, which the preview does not show.

**Colour** is what a canvas is recorded and streamed in, always in SDR:
**Rec. 709**, the one players and platforms expect, or **Rec. 601**, each in
limited or **full range**. Change it only for a tool that asks for it: a
player that does not read the colour of a file shows another one too dark,
too bright or slightly off. Without a graphics card's encoder, a stream
in Rec. 601 does not say so, and shows slightly off colours; files do say
it. It is used from the next start. The virtual camera stays in Rec. 709.

Record and Go Live compose the first canvas that is on, and every other
canvas that is on beside it, each at its own size and frame rate with
an H.264 encoder ([which one](recording-and-library.md#which-encoder)), and
made smaller without one (640×360 for a 1920×1080 canvas, at
most 30 frames per second); a recording or a destination chooses its canvas
([Recording](recording-and-library.md#settings--recording),
[Streaming](streaming.md#destinations)). The Production tab draws the PC
canvas and, while a Mobile canvas is on, the Mobile one beside it.

## Advanced

- **System**: what this computer offers Open Record (Windows version,
  graphics adapter, the NVIDIA encoder, window transparency, display
  capture, drawing, the video encoder, window surfaces) and the path
  Open Record takes where something is missing. **Check again** looks
  again.
- **Settings backup**: see
  [Settings backup and accounts](backup-and-accounts.md#settings-backup).
- **Graphics card and threads**: the card that composes and encodes your
  recordings and streams, on a computer with several, and how many
  threads a software encoder may use. Both are **Automatic** until you
  choose. A change is used by the next recording or stream that starts;
  what is running is left alone. A card that is no longer in the computer
  stays chosen, the automatic choice is used until it is back, and the
  page and Record say so. The preview and the virtual camera stay on the
  card of the main display. Not checked for this guide on a computer with
  two graphics cards.
- **Adaptive resources**: see
  [Streaming](streaming.md#adaptive-resources).

Not on the page: the logs go to standard output only, and a Windows release
build has no console, so they are not shown. `RUST_LOG` sets their level.
`OPENRECORD_CONFIG_DIR` replaces the settings folder.

## Privacy

Settings > Privacy says what is sent from this computer and what is kept
on it:

- Open Record never sends what you record, stream or type.
- Reports and statistics are **sent only after you say yes**. Open Record asks
  when it first opens, and each of the three has a switch here.
- **Crash and error reports** say what failed, your versions of Open Record
  and Windows, and the last lines of the log, without keys, paths or names.
  A full disk or an unplugged device is not an error and sends nothing.
  The project's server keeps them for 90 days, without your address.
- **Performance statistics**: for each recording or stream of 30 seconds or more, one summary
  says how it ran: the parts of your computer, the encoder and video settings,
  how much of the computer it used, how smooth it was and what was lost. It
  has no title, name or address, and says of a stream only the kind of
  platform. It is sent once you stop recording and streaming, or the next time
  you open Open Record. The project's server keeps it, with the day only, for
  25 months.
  - **Standard**, **Advanced** and **Diagnostic** choose how much is measured.
    Diagnostic goes back to Standard after 24 hours.
  - **Show the last summary** shows exactly what is sent.
    [What the statistics hold](../../telemetry.md) explains each field.
- **Usage statistics**: Open Record counts on
  your computer how often and how long you use it, and sends the totals once a
  week.
- Turning a statistics switch off deletes what was waiting to be sent.
- Crash logs stay on this computer; a report is made from them
  ([Recovery](recovery.md#when-open-record-itself-crashes)).
- Streams go only to the channels you turn on, or to your relay alone
  while it is on, once you press Go Live, and a stream key only to its
  own server.
- Browser sources, network streams and network sounds connect by
  themselves to the address you gave them, at a start too, while they are
  in use: a picture while something shows it, a sound while it is in the
  audio routing. Scenes you import can hold some.
- What the chat, a platform sign-in and the titles set at Go Live contact.
- What a plugin you turn on can contact: one that runs as a program can
  use the network, one in the sandbox cannot.
- The update check asks GitHub for the list of releases, with no
  account, token or identifier.
- **Crash logs**: where they are and how many, with **Open folder** and
  **Delete…**.
- **How long files are kept**: off unless you turn it on. **Turn on…**
  first says how many old crash logs and update installers would go, then
  asks. From then on those older than the days you chose are removed each
  time Open Record closes. Recordings, copies and settings are never
  removed.
- Where each kind of data is kept: destinations, sign-ins, the relay,
  preferences, scenes, the layout, the audio routing, recordings and the
  file of a running Instant Delay.

## Updates

- **Check now** asks GitHub whether a newer version exists.
- **Look for updates when Open Record starts**: once per start, in the
  background; a check that gets no answer shows nothing.
- When a newer version exists, Open Record asks as it starts whether to
  install it. **No** keeps your version until the next start, which asks
  again. **Yes**, like **Update** on this page, downloads the installer,
  checks its SHA-256 against the release's checksum list and starts it;
  Open Record closes and the installer opens the new version. Nothing is
  installed while a recording or a stream runs. A portable copy replaces
  its own files and starts again; in a folder it cannot write to, it opens
  the download page instead. Releases are not
  signed yet: the checksum shows the file is the one the release lists,
  not who published it.
- **Going back to an older version**: install it from the release page.
  Settings saved by the newer version are left as they are; the older one
  says so and starts without them. The first save after an update keeps
  the file of the version before beside the new one, with its format in
  its name (`preferences.json.last-v30`): close Open Record and give it its
  first name back to use it again.
- A development build never looks for updates, and the page says so.
