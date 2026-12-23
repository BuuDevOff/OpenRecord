# ADR-0190: Stream titles per destination, and platform terms on simultaneous streams

- **Status:** accepted (2026-12-22, by the owner); decision 5 is
  changed by ADR-0341: the terms are shown, and a start is not refused
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` section 9 ("Implement provider
  metadata/title/category where official APIs permit; respect platform
  terms and simultaneous-stream restrictions"), 9.1a (the platform
  catalog), 9.3 (OAuth sign-in); ADR-0014 (destinations, the catalog and
  the credential store), ADR-0072 (Go Live), ADR-0178 (stream profiles
  per destination, whose storage pattern this follows), ADR-0179 (the
  stream relay), ADR-0189 (OAuth sign-in).
- **Code:** `crates/domain/src/stream/metadata.rs` (`StreamMetadata`);
  `crates/domain/src/stream/simultaneous.rs` (`SimultaneousStreams`,
  `simultaneous_streams`, `check`, `DOCUMENTED`);
  `crates/application/src/ports/destinations.rs`
  (`DestinationRepository::metadata` and `set_metadata`);
  `crates/application/src/ports/destinations/metadata.rs`
  (`ProviderMetadata`, `MetadataError`, `NoProviderMetadata`);
  `crates/application/src/services/destinations/metadata.rs`
  (`METADATA_APIS`, `MetadataApi`, `MetadataPublisher`, the metadata
  methods of `DestinationService`);
  `crates/application/src/services/live.rs` (`check_terms`,
  `with_metadata`, `with_simultaneous_policy`, `metadata_outcomes`);
  `crates/storage/src/destinations/schema.rs` (format 3);
  `crates/streaming/src/provider_metadata.rs` and its `twitch`,
  `youtube`, `kick` and `json` modules (`HttpProviderMetadata`);
  `crates/ui/src/views/settings/destinations/stream_metadata.rs` (the
  Title section of the destination form).
- **Supersedes / superseded by:** decision 4 is changed by ADR-0348 (proposed): the
  titles are sent once the stream runs.

## Context

A destination holds its platform, channel, protocol, server and stream
profile. TASK.md section 9 asks for two more things: setting the
stream's title and category where a platform's official API permits it,
and respecting platform terms, among them terms that forbid streaming
to another service at the same time.

Three facts shape the answer:

1. **No sign-in exists in the app yet.** Every API that sets a title
   needs the user's OAuth access token. ADR-0189 adds the sign-in flow
   in parallel; nothing yet stores a token per destination or refreshes
   one.
2. **The catalog may not guess.** Every catalog field comes from an
   official page read and cited (ADR-0014). The pages the catalog cites,
   read on 2026-12-12, say nothing about streaming elsewhere at the same
   time. This change was written without network access, so no new page
   was read.
3. **`Destination` and `PlatformInfo` are struct literals** used across
   the tree, which other work changes at the same time (the reason
   ADR-0178 kept the profile beside the destination rather than in it).

## Decision

### 1. A title and category per destination, saved beside it

`StreamMetadata` holds a trimmed title and a category identifier. The
title is one line of at most 140 characters, the category at most 64
characters without spaces. These are Open Record's own bounds, not a
platform's. `Debug` says only whether each is set. Only the constructor
makes one, so every value in memory or on disk is within bounds.

The repository port gains `metadata` and `set_metadata`, provided
methods that mirror `profile` and `set_profile`: an upsert keeps the
metadata, a removal forgets it, and a store that keeps none answers none.
The in-memory store, the routing-aware wrapper and the JSON file keep it.

The destination file is written in the lowest version that holds what it
carries: 1 with neither profiles nor metadata, 2 with profiles only, 3
once a destination has metadata. A build that reads up to version 2
refuses version 3 rather than dropping the titles. Versions 1 and 2
still load. Metadata this build cannot read leaves its destination
without one instead of setting the list aside.

### 2. A port, and the platforms whose API permits it

`ProviderMetadata::apply(destination, platform, metadata)` sets the
metadata on the platform. Each `MetadataError` prints a fixed sentence
and carries no server text.

`METADATA_APIS` lists the platforms whose official API lets a streaming
tool set the title and category, with the API reference each adapter
follows:

| Platform | Request | Category |
| --- | --- | --- |
| Twitch | `PATCH /helix/channels?broadcaster_id=` with `Client-Id`; `title`, `game_id` | game ID, a number |
| Kick | `PATCH /public/v1/channels`; `stream_title`, `category_id` | category ID, a number |
| YouTube | `GET /youtube/v3/videos?part=snippet&id=`, then `PUT /youtube/v3/videos?part=snippet` | video category ID, a number; title and category both needed |

**These endpoints, fields, scopes and status codes are not verified.**
They follow the API references as the author knew them. The pages were
not read for this change. The owner checks each one against the
official page before an exchange is wired to a real sign-in. YouTube
needs the closest check: an update of the snippet replaces every
writable field of it. The adapter therefore reads the snippet first and
sends back its description, tags and languages. A writable field left
out of that list would be cleared on YouTube.

Every other platform in the catalog has no such entry. Its form says to
set the title on the platform's own site.

### 3. Adapters that build requests and send nothing

`openrecord-streaming` holds `HttpProviderMetadata`, the port's adapter.
It takes a destination's sign-in from `ProviderSessions`: the access
token, Twitch's client ID, and the broadcaster or broadcast to change.
Per platform, a module builds the requests. An `HttpExchange` sends each
request with the token beside it, never inside it, so `Debug` output of a
request holds no token, title or channel. Statuses map to fixed errors:
401 means the sign-in expired, 403 not allowed, 400/404/409/422 refused,
429 rate limited, anything else unreachable. A platform outside the list
answers `NoApi` and empty metadata sends nothing, both without a
request.

The crate has no JSON library and may not add one. Strings are written
by a small escaper, and the YouTube reply is read by a reader bounded to
1 MiB and 32 levels. The crate ships **no exchange**: nothing here can
reach a platform. The tests send to a server on the loopback interface.

### 4. Titles set at Go Live, never in the way

`MetadataPublisher` hands the saved metadata of the enabled destinations
to the port, one after the other. A platform without an API, or metadata
not in its API's form, is answered without calling the port. One failure
does not stop the others. With a publisher (`LiveService::with_metadata`),
Go Live publishes after the terms check (section 5) and before the
pipeline opens. What each destination came to is kept for the UI
(`metadata_outcomes`), and a failure never stops the stream. The
composition root installs no publisher yet. Doing so needs a
`ProviderSessions` over ADR-0189's sign-in and an HTTPS exchange.

### 5. Terms on streaming elsewhere at the same time

`SimultaneousStreams` says what a platform's terms say: not documented,
allowed, or alone (no other destination while live on it). A platform
is marked allowed or alone only through `DOCUMENTED`, an entry that
names the official page saying so. The table is empty, so every catalog
platform reads as not documented. The custom server is the user's own
and reads as allowed. The policy is a table beside the catalog, not a
field of `PlatformInfo`, so no catalog literal changes.

Before anything opens, Go Live checks the platforms of every enabled
channel, resolved or not, since a channel that fails now can be retried
into the stream. A platform that must be streamed to alone refuses a
start with any other channel, through a relay too. The refusal is
`LiveError::Failed` with a sentence naming the platform. With the empty
table nothing is refused. The platforms whose terms are not documented
are logged by identifier, and the destination form says, for each such
platform, that its terms were not checked.

### 6. The Title section in Settings > Destinations

The destination form gains a Title section. For a platform in
`METADATA_APIS` it shows a stream title field and a category field,
with the platform's hint for the category. Both are checked as the
service and the adapter check them: the domain bounds, a numeric
category, and YouTube's both-or-neither rule. A refusal shows under the
fields once the user has tried to save. Every platform gets a line on
whether this build sends the title (it saves it but does not send it
yet) and a line on what the catalog knows of its terms. Saving writes
the metadata only when it changed. A platform without an API keeps what
it had.

## Consequences

- Titles and categories are saved, shown and checked, but no title
  reaches a platform until a sign-in and an exchange are wired. The form
  says so.
- The terms check works and is tested with a stand-in policy, but it
  refuses nothing in this build. That changes only when an official page
  is read and cited in `DOCUMENTED`.
- A destination file with a title is format 3, which earlier builds
  refuse.
- The titles are set on the start path, before the pipeline opens, one
  request after the other. Once a real exchange is wired, a slow API
  delays Go Live by up to its timeout per request (two for YouTube), and
  a title is changed even when the start then fails (a paused recording,
  a launch failure). Moving the publish after a successful start, or to
  a thread of its own, is left for the wiring, when the exchange's
  timeouts are known.
- Wiring the adapter later needs no change to the application side:
  only a `ProviderSessions`, an `HttpExchange` over HTTPS and
  `LiveService::with_metadata` in the composition root.

## Owner checks

1. Read each API reference in `METADATA_APIS` and correct the requests in
   `crates/streaming/src/provider_metadata/` before wiring them. Check
   the endpoint, method, fields, scopes and success status, and for
   YouTube the list of writable snippet fields sent back.
2. Read the terms of the catalog's platforms on streaming elsewhere at
   the same time, and add each one that states a rule to `DOCUMENTED`
   with its page.
3. Decide whether a title failure at Go Live should be shown in the
   Channels panel (`metadata_outcomes`).
