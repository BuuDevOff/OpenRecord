# ADR-0452: Plugins as destinations of Go Live

- **Status:** Proposed.
- **Date:** 2026-12-30
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 12.9d; ADR-0023 (streaming ports), ADR-0179 (relay),
  ADR-0306 (streams for plugins), ADR-0312 (one transport per protocol),
  ADR-0449 (audio effects of plugins).
- **Code:** `crates/plugins/src/destinations.rs`,
  `crates/plugins/src/media.rs`; `crates/domain/src/{platform,stream}.rs`;
  `crates/storage/src/destinations/schema.rs`;
  `crates/ui/src/views/settings/destinations/plugin_choice.rs`;
  `apps/desktop/src/plugin_destinations.rs`.
- **Tests:** `crates/plugins/tests/destination_of_go_live.rs`,
  `crates/plugins/src/destinations/tests.rs`,
  `crates/ui/src/views/settings/destinations/plugin_choice_tests.rs`.
- **Supersedes / superseded by:** adds to ADR-0306, under which the host could
  hand a stream to a plugin and nothing in the app did.

## Context

A plugin that holds `stream-output` can receive an encoded stream, but Go Live
offered none. The streaming service already gives each destination a queue, a
thread, tries again after a failure and a status, over one port,
`PublishTransport`.

## Decision

1. **A plugin is one more protocol behind that port.** `Protocol::Plugin`, whose
   address is `plugin://` and the identifier of the plugin. The live service has
   no path of its own for it: starting, stopping one channel, Retry, the canvas
   and the encoder of a channel work as for the others.
2. **The user adds it in Settings > Destinations.** The picker has a **Plugin**
   tile, and the form lists the installed plugins that hold the permission. It is
   an entry of its own beside the platforms, not one of the catalog, which holds
   only what an official page says.
3. **No key.** None is asked for. None is read from the credential store for it,
   and the plugin is told no channel name or address either: only the codecs,
   the sizes and the packets.
4. **The stream starts for the plugin at a keyframe**, which is time zero, and
   ends with `stream-end`. It is told of the codec configuration first. It gets
   the picture in H.264, HEVC or AV1, and the one mix of its channel in AAC, or in
   Opus on a computer without an AAC encoder.
5. **A slow plugin waits alone.** At most 256 packets or 16 MiB wait for it. Then
   its own thread waits, its queue drops pictures up to the next keyframe and
   counts them, and the channel reads Congested. After 10 seconds without taking
   anything it counts as lost and is tried again. The limit leaves room for the
   heartbeats and for the end of the stream.
6. **A plugin that is off or stops is tried again** as a closed server is, then
   the channel reads failed, with Retry. Turned on meanwhile, it joins.
7. **One channel for each plugin.** The protocol carries one stream. The form
   refuses a second channel on the same plugin, and so does the transport.
8. **The destinations file goes to version 4**, written only once a destination
   is a plugin. An older build says that the file is newer.

## Instant Delay

It works on such a channel without more code: the delay feeds the queue of the
channel, before the plugin is handed anything. Where a plugin sends the stream is
not known, so Competitive Protection counts it as public. The user can leave it
out, as any channel.

## Options considered

- **A path of its own in the live service.** It would repeat the queue, the
  drops, the retries and the statuses.
- **A custom server with a plugin address.** No new entry, but Competitive
  Protection leaves custom servers out: a plugin that publishes would not have
  been covered.
- **Several streams for each plugin.** Needs a number in each message, so a new
  host API. Nobody asked for it yet.

## Consequences

- **Live means that the plugin takes the packets.** The protocol has no message
  for a plugin to say that its own server refused it. It can show a notification.
- Through a relay the plugin gets nothing: the stream goes to the relay alone. The
  form says so.
- The upload estimate counts the stream once, without overhead: whether the plugin
  sends it anywhere is not known.
- A plugin may be up to 256 packets behind, more than two seconds at 60 pictures a
  second, before it reads Congested.
- The performance statistics may now name the protocol `plugin`.
- **Not verified:** a plugin that sends the stream to a real server, and the form
  on screen. The delay was not run with a plugin; its tests use other
  destinations.
