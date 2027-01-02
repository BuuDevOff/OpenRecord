# Audio routing and the mixer

Part of the [Open Record user guide](../user-guide.md).

Open Record mixes sound in its own real-time engine (WASAPI on Windows).
The routing (inputs, buses, tracks, effects and how they connect) is
saved in `audio-routing.json` in your settings folder.

**What has been tried.** The engine, the mixer and the routing are
covered by automated tests with simulated devices. A real microphone was heard in
streams to YouTube, Twitch and Kick, and unplugged then plugged back during a
recording. Listening on real speakers or a headset was not checked for this guide.

## One track, or several

A new profile has **one track**, "Track 1". Every source you add goes to
the Master bus, and Master goes to that track: a recording holds one audio
track with all your sound. Most people need nothing else.

For several tracks, such as your voice apart from the game:

- turn on **Several audio tracks** in Settings > Audio > **Recorded
  tracks**. It shows a Record switch per track and the default track;
- add a track in the patchbay (Advanced routing mode, see below), send a
  sound to it, and wire it to the **Recording** box.

If your routing already has several tracks, it is kept as it is and their
controls stay shown, whatever the switch says. A profile that never changed
its routing has no routing file, and starts with one track like a new one.

## Inputs

- **Desktop Audio** is there by default: what the default playback
  device plays, captured by loopback.
- **A microphone, another playback device or one application** is added
  with **Add** at the top of the mixer, or in Settings > Audio >
  **Sources**. It feeds the Master bus at once. The default
  microphone follows the system's choice; a device named in the list
  stays that device. An application is listed while it plays sound, is
  remembered by its program name, and is heard again when it comes back
  (Windows build 20348 or later).
- **A sound from the network** is added in Settings > Audio >
  **Sources**, with **Add a sound from the network** and its address, such as
  `http://192.168.1.20:8000/live.wav`: the live sound of another
  computer, or of a program of this one, served as WAV over HTTP. For
  one, `ffmpeg -f dshow -i audio="Microphone" -f wav -listen 1
  http://0.0.0.0:8000/live.wav` serves a microphone. It is heard while it
  is served, and again when it comes back. It is not encrypted on its way.
- **The sound a plugin makes**, such as a metronome, is added there too,
  under **Plugins**, once a plugin that provides an audio source is
  installed ([Plugins and the marketplace](plugins-and-marketplace.md)).
  It is heard while the plugin is on. Its row says when the plugin is
  off, was stopped by a fault or is not installed any more, and how many
  times its sound came too late: a short silence takes its place.
- **Audio file** sources of your scenes each get an input of their own,
  named after the source and sent to the Master bus. You hear one while
  the active scene shows it; it is muted otherwise. See
  [Scenes and sources](scenes-and-sources.md#adding-a-source).

An application is part of Desktop Audio too: mute one of the two to hear
it once. **Remove** takes a source out; undo in the mixer brings it back.

**When a device is missing.** Its strip says so in red, with the name of
the device: press it to choose another one. The strip works again by
itself when the device is back. If a device of the mixer is unplugged while
you record or stream, or was not there when you started, Open Record says
which input is silent, and says so again when its sound is back. The
recording or the stream goes on. An input that is muted, or only
listened to, is not reported. A recording or a stream started without any
sound is reported too.

**When nothing is heard.** If a recording or a stream is silent for its first
10 seconds, Open Record says so once. A new profile has Desktop Audio alone, so
a voice is not recorded until you add a microphone. A microphone that removes
noise can be silent until you speak, and is reported too. A silence after a first
sound is not reported, nor is one that you chose: every input muted, or the
track or the mix itself. A paused recording counts no time, and a recording
started during a stream has its own first 10 seconds.

**Lining sound up with a picture.** Each source has a delay from 0 to
1000 ms, in steps of 10 ms, beside its name in **Sources**: raise it for
the microphone when your camera's picture arrives late.

## The mixer

![The mixer: a strip for each source, bus and track](../../assets/screenshots/mixer.png)

The **Audio mixer** is docked under the preview or on the right (with
the button that moves it); Ctrl+Shift+M collapses or expands it. There is
one strip per input, bus and track, each with:

- a fader, mute, solo and pan (**Centre**, or so many % left or right);
- a gain trim from -24 to +24 dB on input strips, applied before the
  effects;
- a stereo meter with peak hold and a clip indicator (press it to clear);
- the strip's Aux sends, each reading the strip after its fader
  (**Post**), before it (**Pre**) or before the effects (**Pre-FX**), with
  its own level and mute;
- a name and a colour, changed from the strip's name (**Name and
  colour**, **Rename…**);
- its device, under its name: press it to choose another one, mute the
  source or remove it;
- a headphones button, to hear the source yourself.

**Hearing a source, and stopping.** Press the headphones of a strip to
hear it; press them again to stop. The line at the top of the mixer says
who you hear and on which device, such as "You hear Microphone on
Speakers". **Stop listening** beside it stops everything at once, and Undo
brings it back. If you hear yourself, that is the button to press.

By default the stream and the recordings have the source as well. Right
click the headphones, or press Down on them, to choose **Only me, not the
stream** or **Me and the stream**. When you stop listening to a source that
only you heard, it stays out of the stream.

Press the line itself to choose where you listen (by default the
**Default playback device**). Nothing plays there while you listen to
nothing. A source that would feed back, such as Desktop Audio captured from
the very device you listen on, is not played, and its button says why. A
device output, such as a virtual cable, is not part of this: it keeps
playing when you stop listening. Not heard by hand for this guide.

## Effects

The effects button of a strip opens its effect chain: EQ, compressor,
limiter, gate, delay, reverb and noise suppression, up to 16 effects,
each with its own bypass, and undo. Presets can be saved, applied,
renamed, deleted, exported to a file and imported; some presets come
built in. The noise suppressor is not a voice model: a sound held for
several seconds counts as noise.

Installed plugins that change the sound are listed after these. An effect
of a plugin delays the sound by 20 ms. While its plugin is off or stopped,
the sound goes on without the effect, and its card says why.

## Routing: Simple and Advanced

Settings > Audio has a **Routing mode** switch with two modes over the
same routing:

- **Simple** lists the inputs in three groups (**Microphones**,
  **Desktop audio**, **Applications**) with a volume, a mute and a
  checkbox per track when the routing has more than one track. A track
  reached through a bus only shows ticked and greyed,
  with the bus named; change it in Advanced mode. Other kinds of input,
  such as audio file sources, are left to Advanced mode.
- **Advanced** shows the **routing matrix**: sources as rows, tracks as
  columns ("Sources → Tracks"). A crosspoint is connected and its gain
  set in 1 dB steps, by pointer or keyboard, with undo; M mutes it, and
  a track can be renamed from its column.

In Advanced mode the mixer also has a **Patchbay** tab beside
**Strips**: a box for each source, mix, effect and track, joined by links
that brighten with the sound.

- **See where a sound goes.** Put the pointer on a box or a link: all that
  feeds it and all it reaches stays lit, the rest fades, and the line at the
  bottom says it, such as "Microphone → Master → Track 1".
- **Join two boxes.** Click the round port on the right side of a box, then
  the box its sound goes to. Do it again to part them. You can also drag from
  the port. Boxes that cannot take the sound fade, and say why when you point
  at them.
- **With the keyboard.** Enter selects the first box, the arrows go from box
  to box, Enter starts a link, the arrows choose its target, Enter confirms
  and Escape gives up. Shift and the arrows move the view.
- **The buttons at the top** add a box, find one by name, tidy up (sources
  on the left, tracks on the right), show everything and zoom. Ctrl+Z undoes
  any of it but the zoom.

The right click menu groups, arranges and aligns boxes, mutes or removes
links, and puts a link's gain back to 0 dB. A small map shows when part of
the graph is out of view; N hides it.

A link reads the strip it leaves at one of three points, chosen in its
context menu or with P: after the fader, before it (**Make pre-fader**,
marked "Pre"), or before the effects (**Make pre-effects**, marked
"Pre-FX"). A link before the effects carries the sound untouched, even
while the strip is muted: record your voice as it is on one track while
the stream hears it processed.

**Duplicate** in the menu, or Ctrl+D with a link selected, adds a second
link between the same two boxes that reads another point, with its own
gain and mute, for example some of the untouched voice under the processed
one. The two add up, so lower one if the result is too loud. Two boxes can
be joined by three links, one per point.

**Where the sound ends.** At the right of the graph stand a **Recording**
box and one box per stream channel you saved, with the channel's name.

- **Recording** takes tracks. Wire a track to it as you join two boxes:
  click the track's port, then the Recording box. Each wired track is one
  audio track of the file, in the order of your tracks. Wire a second
  track and the file holds two audio tracks, each with its own sound. The
  last wire stays: a recording keeps at least one track. A source or a bus
  is refused: send it to a track first.
- **A channel carries one sound.** Wire a track or a bus to it and the
  channel sends that instead of the stream mix. A second wire takes the
  place of the first, and the line at the bottom says so before you click.
  The dashed wire of a channel you wired nothing to is the stream mix.
  A channel with **Its own mix** (Settings > Audio) shows no wire.
- Choose a wired box again to take the wire away, or open the menu of the
  box (right click, or Shift+F10 with the box selected), which lists its
  wires.
- No wire is made or taken away while a recording or a stream runs.

These are the same choices as **Recorded tracks** and **Channels and
VOD** on the Audio page.

Three kinds of box do more than pass sound:

- **Sidechain input**: what you connect to it lowers another strip. Add a
  compressor to that strip, then choose the strip from the sidechain
  input's context menu: your voice then ducks the music.
- **Device output**: what you connect to it plays on a device of its own,
  beside what you listen on: a second headset, an audio interface, or a virtual
  cable another program listens to. Choose the device under **Plays on**
  in its context menu. Up to four can play. A sound the device itself
  gives back, such as what it plays, is kept off it.
- **While recording**, **Except while recording**, **While live** and
  **Except while live** let their input through only then.

## The Audio page

Besides the routing, Settings > Audio sets:

- **Recorded tracks**: the layout, the codec and the bitrate of each
  track and, with **Several audio tracks** on or more than one track,
  which tracks a recording writes, in file order. Recordings carry at
  least one track. **AAC** takes mono, stereo or 5.1 and plays almost
  everywhere; **Opus** also takes 7.1 and goes into MP4, MKV and WebM;
  **FLAC** and **PCM** keep every sample and go into MKV only. The library
  can export the stems of AAC and PCM tracks, not of Opus or FLAC ones.
- **Default track**: the track a player selects first, shown with
  several recorded tracks.
- **Stream mix**: what streams carry (the Master mix by default), unless
  a channel has a mix of its own.
- **Channels and VOD**, on the same card: what each channel sends (the stream mix, a bus, a
  track, or **Its own mix** with a switch and a level per source), and the
  **VOD track** sent beside the live sound to Twitch.
- **Sources**: the inputs, their device, their delay, the buffer size their
  device takes, and what can be added. A line under a source says when its
  device is missing, and how late you hear it while you listen to it.
- **Listening**: the devices you listen on, **Stop listening**, and what
  cannot be heard there without feeding back.
- **Outputs**: the whole mix on another device too, such as a virtual cable.

The tracks, the mixes and the VOD track cannot change while a recording
or a stream runs: each keeps those it started with. The page warns when the
Monitor bus feeds a track or the stream mix, since solo and the
monitor's fader would then change what is recorded or streamed.
