# ADR-0306: Pictures, sound and streams for plugins, on their two pipes

- **Status:** accepted (2026-12-23, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** ADR-0064 (media plugins as processes, shared memory
  rings), ADR-0086 (the manifest's formats), ADR-0215 (protocol 1),
  ADR-0233 (packages, the examples); `TASK.md` 12.1, 12.2 and 12.5.
- **Code:** `crates/plugins/src/media.rs`, `protocol/media.rs`,
  `protocol.rs`, `process.rs`, `supervisor.rs`, `sdk.rs`, `pack.rs`;
  `templates/plugins/`;
  `crates/application/src/ports/plugin_pictures.rs`,
  `services/scene_sources/inputs/plugin.rs`;
  `crates/ui/src/views/production/scenes/plugin_settings.rs`;
  `apps/desktop/src/plugin_pictures.rs`.
- **Tests:** `media/tests.rs`, `protocol/tests.rs`,
  `tests/process_plugin.rs`, `tests/example_plugins.rs`,
  `tests/plugin_source.rs`, `tests/fuzz_plugin_input.rs`; application
  `plugin_tests`, UI `plugin_settings_tests`, desktop
  `plugin_pictures_tests`; `tests/media_speed.rs`, run by hand.

## Context

Protocol 1 carried notifications and stored values only. The example
source, effect, widget and destination made their media on their own side
and reported it through their storage: no plugin could give Open Record a
picture. ADR-0064 planned a shared memory section per plugin, with rings
for frames and samples. That needs `unsafe` system code on each platform,
a layout every plugin language has to follow by hand, and a plugin that
writes into memory the host reads.

## Decision

1. **Media crosses the pipes that exist.** A message with a `bytes` field
   is followed by that many raw bytes. The size is checked against the
   message's other fields and against fixed limits before any of it is
   read: 3840 x 2160 pixels of 4 bytes, 8192 samples of up to 8 channels,
   8 MiB for a packet.
2. **Open Record leads.** `draw-frame` asks for the picture of a time and
   is answered with `video-frame`, or `no-frame` when nothing changed;
   `process-audio` hands over a block, answered with `audio-block`. Each
   answer repeats the request's `seq`. A picture nobody asked for, one
   more than asked, or one of another size stops the plugin before its
   bytes are read. At most one picture and eight blocks are asked at a
   time, so a plugin cannot fill Open Record's memory, and one nobody
   looks at draws nothing. A plugin that answers its heartbeats but not
   what it was asked for two seconds is stopped as unresponsive.
3. **A widget gives a text.** The call `show-text` replaces the plugin's
   picture with a text that Open Record draws: no font or drawing code in
   the plugin.
4. **A destination receives the encoded stream**, `stream-start`,
   `packet` and `stream-end`, as the encoder made it. At most 16 MiB wait
   for a plugin; past that the sender is told it is behind and decides
   what to leave out. This needs a new capability, `stream-output`,
   elevated. It is in format 2 of the manifest, so an older build says
   that the format is newer; a manifest without it is still written in
   format 1.
5. **Host API 0.1.1, protocol 1.** The media messages are sent only to a
   plugin whose manifest needs host API 0.1.1 and that holds the
   capability each is for. One built for 0.1.0 runs as before and never
   meets a message it does not know; a host that offers 0.1.0 refuses one
   built for 0.1.1 before it starts. ADR-0215's rule, a new message is a
   new protocol version, is replaced by this one: a new protocol version
   is needed only when a message a plugin already receives changes.
6. **`PluginMedia` stands in front of the process** and outlives it. When
   the plugin stops, its picture goes, who waits for sound is told and
   keeps the sound as it was, and a stream has to be started again.
7. **The examples are the templates.** `templates/plugins/` holds one
   project per kind, which the workspace builds from there, packages with
   the author's tool, installs and runs in its tests.
   `openrecord-plugin-pack` makes a publisher's key, fills in the entry
   and the hashes, checks the manifest as Open Record does and signs.
8. **A plugin is a source of a scene.** The new source kind holds the
   plugin's identifier and name (scene file version 13). Each view of a
   scene, the previews, the recording, the stream and the virtual camera,
   asks the plugin for a picture at each of its frames through the port
   `PluginPictures` and shows the last one that came; they share one
   plugin process. A text is drawn by the text rasterizer, white with a
   dark outline, 96 pixels high, and scaled with its item. A plugin that
   is off or stopped shows nothing, and the source says to turn it on.

## Consequences

- A plugin in any language that reads and writes its standard streams can
  draw, process sound and receive a stream.
- Measured on the owner's computer, in an unoptimised build, with other
  builds running (`tests/media_speed.rs`, 200 rounds): a 1920 x 1080
  picture is asked for, drawn as one colour and received in 5.7 ms
  (median; 7.0 ms at the 99th percentile), and 480 stereo samples go to
  the example effect and back in 0.29 ms (0.40 ms). A picture is copied
  into and out of the pipe and once more in the host. A plugin that needs
  4K at 60 frames a second will want the shared memory of ADR-0064, which
  can be added behind `PluginMedia` with a later host API.
- Sources and widgets reach the app's scenes. An audio effect and a
  destination work against the host's API and its tests only: no place in
  the mixer or in Go Live offers a plugin yet. `PluginMedia` takes a
  lock, so the audio thread may not call it: an effect in the mixer needs
  a thread of its own between the two.
- A picture is asked at each frame of a view, so a plugin shown by the
  preview and by the recording at once draws for whichever asks first.
- `audio-source` and `video-filter` can be granted and have no message
  yet.

## Alternatives considered

- **Shared memory now.** Faster for large pictures, and the plan of
  ADR-0064; but the numbers above are enough for the sources and effects
  a first host API can show, and the pipes need no `unsafe` code and work
  the same on the three systems.
- **The plugin pushes frames at its own rate.** It would draw while its
  scene is hidden, and the host would need a rate and a memory quota for
  media it did not ask for.
- **Protocol 2.** Every plugin would have to be built again, or the host
  would have to speak two protocols, for messages that no plugin of
  protocol 1 can receive.
