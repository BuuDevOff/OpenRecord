# ADR-0179: Upload estimate before Go Live, and an optional stream relay

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 9.6 ("Implement local direct fan-out and
  optional user-configured relay; estimate aggregate upload bandwidth
  and warn before starting"). Code in
  `crates/application/src/ports/live/upload.rs` (`UploadNeed`,
  `UploadCheck`, `UploadWarning`, `UploadMeter`, `UploadSettings`,
  `RelaySettings`, `RELAY_CREDENTIAL`, `InMemoryUploadSettings`),
  `crates/application/src/ports/live.rs` (`GoLive::upload_check`),
  `crates/application/src/services/live/upload.rs` (`estimate`,
  `capacity`, `check`), `crates/application/src/services/live/relay.rs`
  (`UploadService`, `validate_relay_url`),
  `crates/application/src/services/live.rs` (`LiveService::with_upload`,
  `upload_estimate`, the relay branch of Go Live and of a retry),
  `crates/application/src/services/program_output/planned.rs`
  (`ProgramOutputs::planned_stream`),
  `crates/storage/src/upload_settings.rs` (`upload.json`),
  `crates/storage/src/settings_archive/apply.rs` (reset) and
  `crates/ui/src/views/production/live.rs` (the warning on Go Live).
  Tests beside each. Builds on
  [ADR-0014](0014-destinations-platform-catalog-and-credential-storage.md)
  (destinations and the credential store),
  [ADR-0023](0023-stream-output-transports-fan-out-and-failure-isolation.md)
  (direct fan-out), [ADR-0072](0072-go-live-on-the-program-shared-with-the-recording.md) (Go Live) and
  [ADR-0136](0136-separate-output-mixes-and-audio-per-destination.md) (a mix per destination).
- **Supersedes / superseded by:** none

## Context

Go Live encodes the video once and each audio mix once, and fans the
packets out to every enabled channel over its own connection
(ADR-0023, ADR-0072). Encoding once does not mean uploading once: each
connection sends its own copy. Two channels at 6000 kb/s need about
12.8 Mb/s of upload, which many home connections do not have; the
stream then stalls or drops frames on every channel at once. The task
asks for an estimate of the aggregate upload, a warning before the
start, and an optional relay: one server of the user's that receives
the stream once and forwards it, so the upload is one copy.

Constraints: no new dependency and no network in tests; the frozen
ports (`encoding`, `muxing`, `program`) and the items the UI uses are
left as they are; secrets stay in the credential store.

## Decision

### 1. The estimate

Before a start, `LiveService::upload_estimate` works out what each
connection would send:

- **The video's bitrate** is the one the pipeline runs at for this
  stream, or the one the launcher's `rate_control` gives a stream capped
  at the enabled channels' lowest documented limit
  (`ProgramOutputs::planned_stream`). An encoder that cannot switch to a
  stream's rate (the software AV1 path) does not say it, and the
  estimate is then unknown.
- **The audio**: with a pipeline open (a recording runs), its stream
  tracks' bitrates and what each destination publishes of them; with
  none open, the streaming mix alone at its 160 kb/s, flagged
  `audio_assumed`. Each connection counts the tracks its selection
  names, so a channel with its own mix counts that mix.
- **Which connections send**: every enabled channel whose platform
  takes the codec, when the codec is known (a pipeline runs); every
  enabled channel otherwise. Keys are not read, so a channel missing
  its key still counts: the estimate errs high.

With direct fan-out every connection uploads its own copy of the shared
encodes. `UploadEstimate::encodes` lists the distinct encodes and how
many connections send each; the total is the sum per connection.

On top of the media, each connection's protocol overhead, rounded up:
**4 %** for RTMP and **5 %** for RTMPS (and for the protocols the
transport does not carry yet). These are approximations, not
measurements: TCP and IP headers are 40 to 52 bytes per segment of at
most 1460 (2.7 to 3.6 %), RTMP chunk and FLV tag headers a few dozen
bytes per frame (well under 1 % at stream rates), TLS records about 30
bytes per record of up to 16 KiB (under 0.5 %).

### 2. The upload and the margin

The upload to compare with is the one the user entered
(`UploadSettings::upload_kbps`, 1 kb/s to 10 Gb/s) and the one an
optional `UploadMeter` measured just before; when both are known, the
lower, so that a slow link today and an optimistic entry both warn. A
failed measure counts as none and is logged without its sentence,
which may name a server. Nothing is measured when no connection would
send.

**25 %** of the upload is kept free: a constant bitrate encoder still
sends keyframes larger than its average and fills its buffer in bursts,
TCP resends what was lost, and the computer and the household send
other traffic. `upload_check` warns when the total, overhead included,
passes the upload less that margin; `UploadWarning::exceeds_capacity`
says whether it passes the whole upload too. No upload known, no
bitrate known or no connection: `UploadCheck::Unknown`, and Go Live
starts without a word.

### 3. The warning

`GoLive::upload_check` is a new method with a default (`Unknown`), so
the port's existing items and implementations are unchanged. A press on
Go Live runs it on the background executor first. On a warning nothing
starts: the control's problem line says how many kb/s the stream
needs, how many it should use and of what upload, with the margin, in
English or French; the next press goes live without asking again. The
sentence never names a channel, a URL or a key.

### 4. The relay

`UploadSettings::relay` holds the relay's URL and whether it is on.
`validate_relay_url` takes RTMP and RTMPS only, with the channels' URL
rules (no user name or password, no fragment, a host, a port from 1 to
65535). When it is on, Go Live sends to the relay alone, as one lane
reported under the reserved destination 0:

- the bitrate cap is still the lowest limit of the enabled channels,
  and the codec must be one every enabled channel takes, since the
  stream reaches them through the relay; with no channel enabled the
  relay is taken for a custom server (any codec the transport carries,
  no cap), so Go Live does not ask for a channel;
- the relay publishes the stream's default audio: the streaming mix.
  Mixes per destination are not sent through a relay;
- a retry of destination 0 reads the relay's settings and key again.

The relay's stream key goes to the **same credential store as the
channels' keys**, under `CredentialKey { destination: 0, kind:
StreamKey }` (`RELAY_CREDENTIAL`). The destination service numbers
channels from 1, so no channel gets 0; only a hand-edited destinations
file can, and then the relay refuses to store, use or delete a key, so
the two never share one and the channel's key is never deleted for the
relay. Adding a `CredentialKind` variant instead would change
`CredentialKind::ALL`, which the UI and the storage adapter match
exhaustively. A new key is stored after the settings that name the
relay, and the settings are put back when the key cannot be stored; a
relay is forgotten by deleting its key first. The key is optional, as
for a custom server.

### 5. Storage

`upload.json` in the settings folder (format `openrecord.upload`,
version 1) holds the entered upload and the relay, written atomically
and privately; a missing, corrupt or newer file reads as the defaults
and is left as it was. It is not one of the settings archive's kinds:
it is neither exported nor imported. A reset of the channels deletes
the relay's key with theirs and sets `upload.json` aside with the other
reset copies.

## Consequences

- The user is told before going live when the channels they turned on
  need more upload than they have, with the numbers to decide.
- A relay cuts the upload to one copy; the channels' own statuses are
  then the relay's business. The relay's lane reports its status under
  identifier 0, which no channel row has: what the Channels panel and
  the Go Live summary make of it is not tested, and the panel's Retry
  only retries channels it shows, so a failed relay is retried through
  `GoLive::retry(0)` only (tested in the service, not from the UI).
- The estimate errs high before the first stream or recording, when the
  audio is assumed and the codec unknown.
- `GoLive` gains a defaulted method; `ProgramOutputs` gains
  `planned_stream`; the frozen ports are unchanged.

## Not done, and not verified

- **No real `UploadMeter`.** Measuring needs a server to send to and the
  network; no adapter is written and tests use a fake. The check works
  from the entered upload alone.
- **No Settings page yet** for the entered upload and the relay (URL,
  key, on/off): `UploadService` is ready for one, but the UI services do
  not carry it yet.
- **The app does not wire it yet**: `apps/desktop/src/main.rs` must open
  `upload.json` (`JsonUploadSettingsStore`), build an `UploadService`
  over the destinations' credential store and pass it with
  `LiveService::with_upload`. Until then `upload_check` is `Unknown` and
  Go Live behaves as before.
- **A relay key saved before any channel is lost at the next start.**
  The credential store is named by the destination list's profile
  identifier, which `destinations.json` only stores once a channel is
  saved; with no file yet, each start makes a new one. Until the list
  persists its profile on its own, set the relay's key after adding a
  channel.
- **No run against a real relay or platform**; the relay tests use the
  in-process fake transport. The overhead figures are not measured.
- The software AV1 path gives no bitrate before its pipeline starts, so
  its estimate is unknown.

## Alternatives considered

- **A `CredentialKind::RelayKey`**: cleaner, but changes an enum the UI
  and the storage adapter match exhaustively, and the meaning of
  `CredentialKind::ALL` in the reset.
- **Keeping the relay in `preferences.json`**: other lanes bump that
  format concurrently; a file of its own avoids the clash.
- **Warn against the whole upload**: no headroom for keyframes and
  other traffic, so a stream at 95 % of the upload would pass and stall.
- **Estimate from the encodes only (one copy each)**: true for the
  encoder, false for the upload with direct fan-out.
