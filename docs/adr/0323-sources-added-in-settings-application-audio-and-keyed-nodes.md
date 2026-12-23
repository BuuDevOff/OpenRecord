# ADR-0323: Sources added in Settings, application audio, and keyed and conditional nodes

- **Status:** accepted (2026-12-23, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 6.1i and 6.1j (VOD track and a mix per
  destination), 6.1x (node kinds), 6.2b and 6.2c (microphones and
  applications), 6.4 (sync offset); ADR-0021 (routing model), ADR-0136
  (a mix per output), ADR-0137 and ADR-0201 (application sessions and
  process loopback), ADR-0155 (sync offset), ADR-0173 (audio files as
  streams behind the device port), ADR-0200 (node kinds of the engine).
- **Code:** `crates/application/src/ports/audio/applications.rs`,
  `crates/application/src/ports/audio_inputs.rs`,
  `crates/application/src/services/audio_inputs.rs`,
  `crates/application/src/services/audio_routing/inputs.rs`,
  `crates/audio/src/applications.rs`,
  `crates/audio-devices/src/app_audio.rs`,
  `crates/audio-devices/src/wasapi/stream.rs`,
  `crates/domain/src/audio_routing/model.rs`,
  `crates/storage/src/audio_routing/schema.rs`,
  `crates/ui/src/views/settings/audio_inputs.rs`,
  `crates/ui/src/views/settings/audio_channels.rs`,
  `crates/ui/src/views/production/mixer/patchbay/menu.rs`; for sections 5
  and 6, `crates/domain/src/audio_routing/device_outputs.rs` and
  `network.rs`, `crates/application/src/services/monitor_output.rs`,
  `crates/application/src/ports/audio/network.rs`,
  `crates/audio/src/network/`,
  `crates/ui/src/views/production/mixer/patchbay/playback.rs`,
  `crates/ui/src/views/settings/audio_network.rs`.
- **Supersedes / superseded by:** sections 5 and 6 replace the network
  inputs and physical and virtual outputs that ADR-0200 modelled as node
  kinds and refused.

## Context

The engine and the routing model could do more than a user could reach:

- the backend listed and streamed the audio of one application
  (ADR-0201), and nothing in the app offered or opened one; an
  application input of the routing was silent;
- a microphone could only be added from the patchbay, on the default
  device, and no page listed the devices;
- a source's sync offset, the VOD track and a destination's own mix were
  planned, stored and tested, and only editing the routing file set them;
- the engine ran sidechain inputs and conditional nodes, and the app told
  it whether it records and streams, but the routing document could hold
  neither.

## Decision

### 1. An application is named by its executable and opened behind the device port

`InputKind::Application` keeps the executable's file name, as before. The
plan gives such an input a pseudo-endpoint read in capture mode, as
ADR-0173 does for files: its identifier is a hash of the name, which logs
and metrics may show, and the name itself travels in the reference's name
hint. `ApplicationBackend` (`openrecord-audio`) wraps the platform's
backend and resolves the pseudo-endpoint through a new port method,
`AudioDeviceBackend::running_applications`: the applications that have
audio sessions, one per executable, each with the source
`open_application` opens. The engine core does not change: an application
that plays nothing is a device that is not there.

Windows sends no event when an application opens its first session, so
the control thread looks again at most every second for an application
(5 s for a device). A source that stays away is logged once, not at
every retry.

A process loopback goes on in silence after its process exits, and the
application started again has another process id. The stream therefore
waits on the process too, and ends as a lost device when it exits; the
next resolve finds the new process by its executable.

An application is also part of what its playback device plays. Nothing is
taken out of Desktop Audio: the page says to mute one of the two.

### 2. Sources are listed when asked and added heard

The `AudioInputOffers` port lists what can become an input: the default
microphone and playback device, each active device, and the applications
playing. Settings > Audio asks when the user presses **Add a source**,
never when it is drawn, and listing opens no stream.
`AudioRoutingService::add_input` adds the input with a link into the
Master bus as one undo step, refuses what the routing has no room for,
and adds the same capture once.

The same panel removes an input and moves its sync offset in steps of
10 ms. A negative offset is still not offered (ADR-0155).

### 3. The VOD track and each channel's mix are chosen beside the stream mix

A channel carries the stream mix, a bus, a track, or a mix of its own: a
switch and a level per input. They are routes of the document, set as the
page's other routes are, and not while a recording or a stream runs.

### 4. Sidechain and conditional nodes in the routing document

`ProcessorKind` gains `Sidechain { target }` and `Conditional {
condition, pass_when }`. `RoutingCondition` moves to the domain and the
engine port re-exports it. Validation refuses a sidechain that feeds a
node, keys a missing node, another sidechain or a node already keyed, and
counts the key as an edge when it looks for loops. A removed target
leaves the sidechain keying nothing, and undo brings the key back. The
patchbay's node menu offers a sidechain input and the four conditional
nodes; the target is chosen from the sidechain's own menu, among the
nodes whose effects have a compressor.

The routing format moves to version 10, which adds the two kinds;
earlier files read as they are.

Channel splitters and mergers get no kind of their own in the document:
the channel map nodes already take one side of a stereo signal, and two
more templates now place a mono signal on one side.

### 5. A bus played on a device of its own

The specification's physical and virtual audio outputs are one thing to
the system: a playback device. A virtual cable (VB-CABLE, for one) is
listed beside the speakers. So there is one kind, `BusKind::Output`, a
bus like any other, and `Routes::device_outputs` names the device each
one plays on: four at most, each an engine tap and a device stream. The
patchbay's node menu adds a **Device output**, and the menu of the node
lists the playback devices when it opens and sets the one it plays on, as
one undo step. A device output without a device plays nowhere: there is
no default that would surprise by playing.

The owner of the monitor output (ADR-0254) now owns all of them, with the
same rules: a device is opened only while its bus hears an input, closed
when it does not, and opened again when it comes back; one that fails
leaves the others alone. The feedback guard covers each bus. It also
finds the loop no single bus shows: when one output's device is recorded
by a source another output plays, and so on back to the first, the feeds
that close the circle are muted. Solo acts on Monitor buses only, and an
input monitored only does not reach a device output.

### 6. A live sound served on the network

`InputKind::Network` names an `http://` address, and the engine reads the
WAV sound served there while it is served: what `ffmpeg -listen 1` and
VLC serve with one command. Open Record connects; it listens on no port,
which the threat model does not allow beyond the loopback address.

`NetworkBackend` wraps the device backend, as the application's does: the
address travels in the reference's name hint, the identifier is a hash.
A thread per source connects and reads; while nothing is served the
source is a device that is not there, tried again every second, and every
10 s when the server sent something else than a live WAV. The WAV header
is read by the reader of WAV files. The sound carries no time, so its
frames are placed on a line through what arrived the soonest, 20 ms
later, and the engine's drift correction follows that line. What a server
sends much faster than it plays is a file, and is refused.

An address with a user name or a password is refused: it would be saved
in the routing file. The sound crosses the network in the clear, which
the page says.

The routing format moves to version 12 for both.

## Options considered

- **Receiving VBAN packets**, which Voicemeeter sends. It names its own
  format and is common among streamers, but it needs a UDP port open to
  the local network and a firewall prompt. Left for the owner to ask for:
  the rule of `docs/security/threat-model.md` (section 6) is that a new
  socket listens on the loopback address only.
- **Internet radio** (MP3 and AAC over HTTPS). Left out: it needs a
  decoder fed from a stream and TLS in the audio crate.
- **One node kind for a physical output and another for a virtual one.**
  Rejected: the system does not tell them apart, and neither would the
  code.
- **An application by process id.** Rejected: it does not survive a
  restart of the application, let alone of the computer.
- **Polling the processes of the system instead of the audio sessions**,
  to be ready before the first sound. Left out: it needs another Windows
  API and would offer every process. The first second of an application's
  sound can be missed.
- **Taking the application out of Desktop Audio.** Process loopback can
  exclude one process tree, not several, so it could not hold for two
  applications.
- **Drawing the sidechain key as a link.** Left for later: links are
  connections in the scene model, and a key carries no audio to a node.

## Consequences

- A routing with an application or one of the new nodes is refused by an
  older build, which says the file is newer.
- The state of an application in the Devices panel uses the words of a
  device (disconnected while it plays nothing).
- **Not verified:** no application was captured and no microphone opened.
  The tests use fake devices; the Windows part that runs without a device
  is the list of executables, the build check and the wait on a process.
- The node menu's labels are English only, as before.
- A device output adds the 20 ms its ring holds, as the monitor does, and
  a device's drift is taken up by a skip or a gap (ADR-0199).
- A network source is heard with the delay of its server and 20 ms more;
  its delay can be raised to ride out a poor network.
- **Not verified:** no device output was opened on a real device, and no
  sound was received from another computer: the tests serve it on the
  loopback address, one of them with `ffmpeg`. VLC was not tried.
