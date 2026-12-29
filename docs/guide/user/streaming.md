# Streaming and multistream

Part of the [Open Record user guide](../user-guide.md).

**What has been tried.** Go Live has been tested against local servers
only. No stream has been sent to a real platform for this guide.

## Destinations

**Destinations** are the channels you stream to. In Settings >
Destinations:

1. Press **Add a destination** and pick a platform from the catalog (a
   search field and the categories Gaming, Social, Video, Regional,
   Professional and Self-hosted help), or a custom server ("Any RTMP,
   RTMPS, SRT or WHIP server").
2. Fill in the **Channel** (the name shown in Production), the
   **Protocol**, the **Server address** (or the platform's automatic
   one) and the **Stream key**. The key is masked until you press
   **Show**, never copied, never written to the logs, and kept in the
   Windows credential store, not in the settings files. **Open the
   platform guide** opens the platform's own help in your browser.
   For **SRT**, the address is `srt://host:port`, the port included and
   nothing after it but options; the stream ID goes in
   the key field, the passphrase in its own, and **Latency (ms)** says
   how long the server waits for lost packets to be sent again (120 when
   empty). For **WHIP**, the address starts with `https://` and the
   bearer token goes in the key field.
3. Optionally set the destination's stream profile: **Canvas**, **Video
   codec**, **Video bitrate**, **Frame rate**, **Audio bitrate** and
   **Audio channels**. Destinations on one canvas that leave them
   automatic share its encoder, at the lowest bitrate they all take; one
   that asks for something else gets an encoder of its own, which costs
   this computer more work. A line under the choices says what the
   destination will get. While an [Instant Delay](../instant-delay.md) is
   set, every destination gets the program instead.
4. Optionally set a **Stream title** and a **Category** (Twitch, YouTube,
   Kick and X). They are set on the platform just after the stream
   starts, once its account is connected in Settings > Accounts; the
   stream goes on when the platform refuses them, and a notification says
   which channel and why. YouTube and X
   set the title of one broadcast, the one that is live or else the only
   one waiting: open it on the platform first. With several waiting, no
   title is set. A title saved while the channel is live is sent at once.

**Your destinations** lists them; each can be edited, switched on or
off, and removed. Its form says whether the platform allows streaming
elsewhere at the same time, with the page it was read on. With several
platforms on, a note under **Channels** in Production names those that
forbid it, set conditions, or have no rule Open Record found. It is
information: Go Live starts all the same.

On Twitch, YouTube and Kick, signing in adds the channel with its key; see
[Settings backup and accounts](backup-and-accounts.md#platform-accounts).
A stream key is still what Go Live uses.

## Go Live

**Go Live** streams the program (the same picture as Record: the active
scene, or studio mode's Program) with the stream mix to every channel
that is on, at once, over RTMP, RTMPS, SRT or WHIP. It reads **End
Live** while you are live. With no channel on, it says "Turn on a channel
first."

The **Channels** panel has one row per destination, with its status
(**Offline**, **Connecting**, **Live**, **Reconnecting**, **Stopping**,
**Stopped**, **Failed**) and, while live, its bitrate and whether it is
**Congested**. Its switch starts or stops that channel alone while the
others stay live, and a failed channel can be retried alone; one channel
failing does not stop the others. Under a failed channel, the panel says
why and what to do. Switching a destination off or removing it in
Settings > Destinations takes it off the air too, and so does doing it
while the stream is starting. A destination added, or one that was off at
Go Live, joins at the next Go Live. Through a relay, turn channels on or
off at the relay: Open Record sends it one stream. The transport bar shows
how long the stream has been on air.

A destination whose profile asks for a codec no encoder of this computer
makes fails alone. Settings > Output sets the encoder
([Recording and the library](recording-and-library.md#settings--output-the-video-encoder)).

A key or a server changed while its channel is live is used once you turn
the channel off, then on again; its canvas and its quality change at the
next Go Live.

To hold the stream back by a delay, see [Instant Delay](../instant-delay.md).

Limits in this build:

- SRT carries H.264 or HEVC video and AAC audio, not AV1.
- WHIP carries H.264 video, and its sound is encoded in Opus. A WHIP
  destination turned on while you record goes live from an encoder of its
  own; if that encoder does not open, this channel alone fails. While it is
  part of the stream, no channel can be given an Instant Delay or the
  emergency protection: set the delay before Go Live. With a
  delay already set, the WHIP channel has no sound until the recording
  stops: Go Live says "Codec not accepted" for it. It says the same when
  **B-frames** is not 0 in Settings > Output: WHIP shows pictures in the
  order they arrive. Under an Instant Delay, the emergency picture plays
  without sound on it.
- SRT and WHIP were tested against servers on this computer only, not
  yet against a platform.
- Titles and categories need a platform account, and no platform is set
  up for sign-in in a default install; none was tried on a real platform.
- What a platform says about streaming elsewhere was read on 2026-12-22,
  and terms change: the platform's own page counts.
- Settings > Destinations sets your upload speed, which Go Live checks the
  stream against, and a relay to send to instead. No real relay has been
  tried.
- Each destination is streamed from the canvas its profile takes
  (**Canvas**), each canvas composed on its own pipeline and following its
  own Program. Not checked on NVENC hardware for this guide.
- Left automatic, a destination takes the PC canvas, and Instagram, which
  documents portrait video, the Mobile one. For TikTok or YouTube Shorts,
  choose **Mobile** under **Canvas**.
- With an Instant Delay set, every destination streams the first canvas
  turned on, the PC one by default, whatever its **Canvas**: Settings >
  Instant Delay, **Channels**, names each channel this changes.

## The chat

**Chat** in the transport bar, or Ctrl+Shift+C, opens the chat drawer,
titled **Chat Global**. When you open it, Open Record joins the chats of
your enabled Twitch destinations: with the account connected to the
destination, or, without one, anonymously and listed as **Read only**. To write there, connect the destination's account in Settings >
Accounts, with a sign-in set up for the chat
([OAuth](../../accounts/oauth.md)), and open the chat again; then choose
under **Send to:** which channels a message goes to. A YouTube chat is
read and written to the same way, once the stream is on air; a Kick chat
can be written to but not read. No other platform's chat is joined in
this build. Not tried with a real platform account for this guide. You
can filter by platform (**All platforms**), search messages (**Search messages**), filter by user, show only
messages with or without links, and pin the drawer. Messages show their
time in your time zone, and the author's badges. **Emote pictures** and
**Avatars** are off until you turn them on; they are then loaded from the
platform's servers.

Scroll up to read back: the messages you read stay in place, and a button
says how many new ones came and goes to the newest. A chat that drops is
joined again by itself, and the panel says why it dropped. One that gives
up says what to do; then press **Try again**. If the sign-in of a Twitch
account stops working while you are live, its chat is still read, but you
cannot write to it until you sign in again.

Open Record has no button to delete a message or ban a viewer: do it on
the platform. What is removed there also leaves the chat, the widgets and
the alerts.

With an [Instant Delay](../instant-delay.md), the chat panel is live while
the picture, and the widgets in it, reach your viewers later: they write
about what they see, not about what you see.

A **Chat widget** in a scene shows the same messages in the preview, the
recording, the stream and the virtual camera
([Scenes and sources](scenes-and-sources.md#adding-a-source)). The
drawer's filters do not apply to it: it has its own. It stays empty, and
an **Alert widget** gets no alert, until you open the chat: open it before
you go live.

Which alerts each platform gives:

| Platform | Alerts |
|----------|--------|
| Twitch | Subscriptions, gifted subscriptions, raids and cheers. |
| YouTube | Memberships, gifted memberships, Super Chats and Super Stickers; with a linked account. |
| Kick | None: Kick sends its events to a public server only. |

No platform gives the alert of a new follower yet, and donations made
through another service are not read.

## Virtual camera

The virtual camera lets video-call and other applications see your
program as a webcam, on Windows 11 and on Linux. macOS takes a camera only
from an app signed with a paid Apple developer account, which Open Record
does not have.

- **Virtual camera** in the transport bar installs the camera component
  the first time, through one Windows permission prompt, then starts and
  stops the camera. It shows the camera's status.
- Settings > Virtual camera sets the **Camera name** other apps list it
  under, and removes the component (**Remove the camera component**,
  after a question).
- On Windows, the camera is in the list of other applications from the first
  time Open Record opens with the component installed, before you turn it on,
  and it stays there with Open Record closed. While it is off, they see the
  Open Record picture. An application already open when the camera first
  appears may have to be started again, that one time. Removing the component
  takes the camera out of the list. On Linux it has no picture once Open
  Record has closed.
- While another application watches the camera, it is fed with the
  studio Program, or the active scene outside studio mode, with the same
  kinds of source as Record and Go Live
  ([Scenes and sources](scenes-and-sources.md#adding-a-source)). If the
  program cannot be drawn for it, the transport bar's status line says
  why, and Open Record tries again every two seconds.

**On Linux** the camera is a device of the v4l2loopback module, which you
install with your distribution's packages. Then load it:

```text
sudo modprobe v4l2loopback exclusive_caps=1 card_label="Open Record"
```

Until it is loaded, the button is off and says so. The camera then has the
name given there, at 1920×1080 and 30 frames per second. If your account may
not write to the device, the app says so; many distributions allow the
group `video` to.

**Sizes and frame rates on Windows.** The camera offers other applications 1920×1080,
1280×720, 960×540 and 640×360 at 30 frames per second, and 1920×1080 and
1280×720 at 60 as well. 1920×1080 at 30 comes first, and the application
picks. The program is drawn at the size it picks, so a larger canvas, such
as 2560×1440, never gives the camera more than 1920×1080. Every size is
wider than tall: the camera shows the PC canvas's program, not the Mobile
one's.

The install has run on the owner's machine; the camera has not yet been
seen in another application.

## Adaptive resources

Settings > Advanced > **Adaptive resources** has **Adapt to the load**,
off by default. When it is on and the computer stays loaded, Open Record
lowers the preview's size, then the stream's bitrate, one step at a
time, tells you each step, and raises them again once the load eases.
**May lower the recording** says whether the stream may be lowered while
a recording shares its encoder, and **Lowest stream bitrate** sets how
far it may go. Without an H.264 encoder ([which one](recording-and-library.md#which-encoder)) the software AV1 encoder cannot change its bitrate while
it runs, so only the preview is lowered and these two are not shown. Not
checked under a real load for this guide.
