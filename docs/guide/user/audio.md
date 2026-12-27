# Audio routing and the mixer

Part of the [Open Record user guide](../user-guide.md).

Open Record mixes sound in its own real-time engine (WASAPI on Windows).
The routing (inputs, buses, tracks, effects and how they connect) is
saved in `audio-routing.json` in your settings folder.

**What has been tried.** The engine, the mixer and the routing are
covered by automated tests with simulated devices. The app has not been
heard on real speakers or with a real microphone for this guide.

## Inputs

- **Desktop Audio** is there by default: what the default playback
  device plays, captured by loopback.
- **A microphone, another playback device or one application** is added
  in Settings > Audio > **Sources**: press **Add a source**, then **Add**
  beside what you want. It feeds the Master bus at once. The default
  microphone follows the system's choice; a device named in the list
  stays that device. An application is listed while it plays sound, is
  remembered by its program name, and is heard again when it comes back
  (Windows build 20348 or later).
- **A sound from the network** is added there too, with **Add a sound
  from the network** and its address, such as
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

**When a device is missing.** If a device of the mixer is unplugged while
you record or stream, or was not there when you started, Open Record says
which input is silent, and says so again when its sound is back. The
recording or the stream goes on. An input that is muted, or only
monitored, is not reported. A recording or a stream started without any
sound is reported too.

**Lining sound up with a picture.** Each source has a delay from 0 to
1000 ms, in steps of 10 ms, beside its name in **Sources**: raise it for
the microphone when your camera's picture arrives late.

## The mixer

![The mixer: a strip for each source, bus and track](../../assets/screenshots/mixer.png)

The **Audio mixer** is docked under the preview or on the right (**Dock
below**, **Dock right**); Ctrl+Shift+M collapses or expands it. There is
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
- a monitoring button: **Mon** (**Monitor off**), **Only** (**Monitor
  only (mute output)**) or **Mon+** (**Monitor and output**).

**Monitoring.** While at least one input is monitored, the Monitor bus
plays on the monitoring device chosen in Settings > Audio (by default
the **Default playback device**); nothing plays while none is. Every
change of the routing is checked against feedback first: an input that
would feed back, such as Desktop Audio captured from the very device the
monitor plays on, is kept off the monitor. Not heard by hand for this
guide.

## Effects

The effects button of a strip opens its effect chain: EQ, compressor,
limiter, gate, delay, reverb and noise suppression, up to 16 effects,
each with its own bypass, and undo. Presets can be saved, applied,
renamed, deleted, exported to a file and imported; some presets come
built in. The noise suppressor is not a voice model: a sound held for
several seconds counts as noise.

## Routing: Simple and Advanced

Settings > Audio has a **Routing mode** switch with two modes over the
same routing:

- **Simple** lists the inputs in three groups (**Microphones**,
  **Desktop audio**, **Applications**) with a volume, a mute and a
  checkbox per track. A track reached through a bus only (Desktop Audio
  reaches Track 1 through Master by default) shows ticked and greyed,
  with the bus named; change it in Advanced mode. Other kinds of input,
  such as audio file sources, are left to Advanced mode.
- **Advanced** shows the **routing matrix**: sources as rows, tracks as
  columns ("Sources → Tracks"). A crosspoint is connected and its gain
  set in 1 dB steps, by pointer or keyboard, with undo; M mutes it, and
  a track can be renamed from its column.

In Advanced mode the mixer also has a **Patchbay** tab beside
**Strips**: a node graph with links lit by the meters. You can add nodes
(**Add a node…**), find one (**Find a node**), group, arrange and align
them, mute or remove links, reset a link's gain to 0 dB, and **Fit to
view**.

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

Three kinds of node do more than pass sound:

- **Sidechain input**: what you connect to it lowers another strip. Add a
  compressor to that strip, then choose the strip from the sidechain
  input's context menu: your voice then ducks the music.
- **Device output**: what you connect to it plays on a device of its own,
  beside the monitor: a second headset, an audio interface, or a virtual
  cable another program listens to. Choose the device under **Plays on**
  in its context menu. Up to four can play. A sound the device itself
  gives back, such as what it plays, is kept off it.
- **While recording**, **Except while recording**, **While live** and
  **Except while live** let their input through only then.

## The Audio page

Besides the routing, Settings > Audio sets:

- **Recorded tracks**: which tracks a recording writes, in file order,
  with the layout, the codec and the bitrate of each. Recordings carry at
  least one track. **AAC** takes mono, stereo or 5.1 and plays almost
  everywhere; **Opus** also takes 7.1 and goes into MP4, MKV and WebM;
  **FLAC** and **PCM** keep every sample and go into MKV only. The library
  can export the stems of AAC and PCM tracks, not of Opus or FLAC ones.
- **Default track**: the track a player selects first.
- **Stream mix**: what streams carry (the Master mix by default), unless
  a channel has a mix of its own.
- **Channels and VOD**: what each channel sends (the stream mix, a bus, a
  track, or **Its own mix** with a switch and a level per source), and the
  **VOD track** sent beside the live sound to Twitch.
- **Sources**: the inputs, their delay, and what can be added.
- **Devices**: the **Monitoring device**, each input's device and state,
  the buffer size its device takes, and the latency to the monitor.

The tracks, the mixes and the VOD track cannot change while a recording
or a stream runs: each keeps those it started with. The page warns when the
Monitor bus feeds a track or the stream mix, since solo and the
monitor's fader would then change what is recorded or streamed.
