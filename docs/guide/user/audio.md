# Audio routing and the mixer

Part of the [Open Record user guide](../user-guide.md). Checked against
commit `af471e9c`.

Open Record mixes sound in its own real-time engine (WASAPI on Windows).
The routing (inputs, buses, tracks, effects and how they connect) is
saved in `audio-routing.json` in your settings folder.

**What has been tried.** The engine, the mixer and the routing are
covered by automated tests with simulated devices. The app has not been
heard on real speakers or with a real microphone for this guide.

## Inputs

- **Desktop Audio** is there by default: what the default playback
  device plays, captured by loopback.
- **A microphone** is added in the patchbay (**Add a node…**, then
  **Microphone**); it takes the system's default recording device.
- **Audio file** sources of your scenes each get an input of their own,
  named after the source and sent to the Master bus. You hear one while
  the active scene shows it; it is muted otherwise. See
  [Scenes and sources](scenes-and-sources.md#adding-a-source).

Not in this build: the sound of one application only (the Simple mode's
**Applications** group stays empty), and the sound of video files.

## The mixer

The **Audio mixer** is docked under the preview or on the right (**Dock
below**, **Dock right**); Ctrl+Shift+M collapses or expands it. There is
one strip per input, bus and track, each with:

- a fader, mute, solo and pan (**Centre**, or so many % left or right);
- a gain trim from -24 to +24 dB on input strips, applied before the
  effects;
- a stereo meter with peak hold and a clip indicator (press it to clear);
- the strip's Aux sends, each **Pre** or **Post** fader, with its own
  level and mute;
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
them, make links pre- or post-fader, mute or remove links, reset a
link's gain to 0 dB, and **Fit to view**.

## The Audio page

Besides the routing, Settings > Audio sets:

- **Recorded tracks**: which tracks a recording writes, in file order,
  with the AAC bitrate of each. Recordings carry at least one track; the
  AAC encoder takes mono, stereo or 5.1.
- **Default track**: the track a player selects first.
- **Stream mix**: what streams carry (the Master mix by default), unless
  a channel has a mix of its own.
- **Devices**: the **Monitoring device**. The list of input devices and
  their buffer sizes is not read in this build: the panel says "The
  audio devices cannot be read: this build reads no audio devices."

These settings cannot change while a recording or a stream runs: each
keeps the tracks and the mix it started with. The page warns when the
Monitor bus feeds a track or the stream mix, since solo and the
monitor's fader would then change what is recorded or streamed.

Not in this build: choosing FLAC or PCM for a track (recordings use
AAC), a VOD track sent to a platform, and a choice of input device or
buffer size.
