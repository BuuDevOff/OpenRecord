# ADR-0081: Channel layout per output track

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-21
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 6.1f (mono, stereo and multichannel
  configuration per track) and 6.1l (encoder settings per track). Code in
  `crates/domain/src/audio_routing/encoding.rs` (codec limits,
  `encoding_issues`), `crates/domain/src/audio_routing/commands.rs`
  (`set_track_layout_command`), `crates/domain/src/audio_routing/validate.rs`
  (`RoutingIssue::LayoutNotEncodable`, `BitrateNotEncodable`) and
  `crates/audio/src/graph/convert.rs` (the default conversions; 7.1 to 5.1
  changed).
  Tests in those files and in `crates/audio/tests/routing_scenarios.rs`
  (`each_track_layout_hears_the_standard_up_or_down_mix`). Builds on
  [ADR-0021](0021-audio-routing-model-and-graph-engine.md) (the routing
  document and its default conversions) and
  [ADR-0022](0022-multitrack-audio-encoding-and-output.md) (AAC tracks and
  their limits).

## Context

Every output track of the routing document already has a channel layout
(mono, stereo, 5.1 or 7.1), saved in `audio-routing.json` since its first
version, and the engine already converts what reaches a node with the
default matrices of ADR-0021. What was missing:

- a recorded track whose layout or bitrate the encoder does not accept
  (7.1 in AAC-LC, or 5.1 at the default 160 kbit/s) was only refused when
  the recording started (ADR-0022: "the routing document does not check
  them");
- changing a track's layout left its bitrate and any explicit channel map
  on its connections as they were, so one edit could leave a document
  that does not validate or cannot be recorded;
- the conversions were spot-checked, not checked for every pair of
  layouts against the coefficients they claim.

## Decision

### The codec limits live with the codec choice

`AudioCodecChoice` lists the layouts its encoder accepts and the bitrates
per layout, with a default bitrate per layout. For AAC-LC they are those
of the only encoder this build has (Media Foundation, ADR-0022): 1, 2 or
6 channels; 96, 128, 160 or 192 kbit/s for mono and stereo; 576, 768, 960
or 1152 kbit/s for 5.1; defaults 96, 160 and 768. The AAC format can
carry 7.1, but no encoder here takes it, so 7.1 is not listed. When a
second encoder arrives with other limits, these lists must become the
union the application can actually open, or move behind a port.

### Encoding is checked apart from `validate`

`encoding_issues(document)` reports every recorded track whose layout or
bitrate its codec does not accept. It is not part of `validate`:

- a file that does not validate is set aside as corrupt when it is
  loaded, so a new rule inside `validate` would set aside routing files
  that loaded before (a recorded 7.1 track was valid and saved);
- such a document can still run: its tracks are mixed, metered, tapped
  and monitored; only a recording of it cannot start.

The application can show these issues next to the routing's own and
refuse Record before the encoders are opened. That wiring is not part of
this decision's code (the application layer was outside this change).

### One undoable step changes a layout

`RoutingDocument::set_track_layout_command(track, layout)` returns one
batch: the track's new layout; every connection into or out of the track
whose explicit channel map names a channel the new layout lacks loses its
map, so it falls back to the default conversion; and, if the track is
recorded and its bitrate does not suit the new layout, the codec's default
bitrate for it. A layout the codec cannot encode is still set, and
`encoding_issues` reports it.

### The conversions follow ADR-0021, with FFmpeg's 7.1 to 5.1 fold

They are now tested for all sixteen pairs: 5.1 and 7.1 fold to stereo
with the ITU-R BS.775 coefficients (centre and surrounds at −3 dB, LFE
dropped), to mono as the mean of that pair; up-mixes place channels
without synthesising any. One rule changes: ADR-0021 folded 7.1 to 5.1
with back and side at −3 dB each, so a 5.1 signal through a 7.1 node came
back with its backs at −3 dB. The owner chose FFmpeg's fold on
2026-12-21: each back stays at unity and its side is added at −3 dB. A
5.1 signal through a 7.1 node now comes back unchanged, and ADR-0021 is
amended to match.

## Options considered

### The limits inside `validate`

One place for every rule, and an invalid edit would keep the last valid
routing running. Rejected: it would set aside saved files as corrupt, and
it would stop a document from running for a reason that only concerns
recording.

### The limits behind an application port

The domain would not know Media Foundation's bitrates. Rejected for now:
there is one encoder, the routing document already names the codec and
bitrate, and the editor needs the lists to offer valid choices. Revisit
with a second encoder.

### A new `RoutingCommand` variant for the layout

Rejected: a batch of existing commands gives the same undo and redo, and
no match on `RoutingCommand` outside the domain has to change.

## Consequences

- An editor can offer, per track, only the layouts and bitrates the codec
  takes, and show why a recording would not start before Record.
- The routing file format does not change: the layout was already saved
  (`"mono"`, `"stereo"`, `"5.1"`, `"7.1"`), and so were codec and bitrate.
- Remaining: the application layer surfacing `encoding_issues` (routing
  service issues, Record refusal) and the routing matrix UI (6.1a).
- In a 7.1 to 5.1 fold, a back channel's own signal is 3 dB louder than
  before; the sides are unchanged. The engine never clips; the meters show
  a fold above full scale.
