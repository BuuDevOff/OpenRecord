# ADR-0214: Chat providers, moderation, sanitizing and rate limits

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` section 10 (10.1 adapters and the read/write
  matrix, 10.2 unified chat, 10.6 sanitizing and rate limiting);
  ADR-0087 (Chat Global core model, amended here); ADR-0002 (hexagonal
  architecture); ADR-0023 (RTMPS and its TLS); ADR-0189 (platform
  sign-in).
- **Code:** `crates/domain/src/chat/` (`ProviderId`, deletions in
  `ChatHistory`, `LinkFilter` and the user filter, `links`, `sanitize`,
  `RateLimiter`), `crates/application/src/ports/chat.rs`
  (`ChatProvider`, `ChatConnection`, `ChatSink`, `ChatEvent`,
  `ChatStatus`, `ChatError`, `ChatCapabilities`),
  `crates/application/src/services/chat.rs` and `chat/` (joining, event
  merging, `send`, `ChatLine`), `crates/streaming/src/chat/` (Twitch IRC).
  Platform matrix: `docs/accounts/chat-providers.md`.
- **Supersedes / superseded by:** amends ADR-0087 decision 2 (where
  untrusted text is made safe) and decision 4 (filter parts).

## Context

ADR-0087 gave Chat Global a model with no adapters. The next steps are
the provider adapters, moderation (a moderator deletes a message, times a
user out, clears the chat), filters by user and by links, making hostile
text safe on screen, and keeping outgoing messages under each provider's
cap so an account is not locked out. Twitch is the first adapter because
it documents an anonymous read over IRC that needs no sign-in, so it can
be built and tested without credentials.

## Decision

1. **Port.** A `ChatProvider` names its platform, states its
   `ChatCapabilities` (read, write with the current sign-in, the
   provider's longest message, its `RateLimit`) and `join`s one channel,
   returning at once with a `ChatConnection`. The adapter connects,
   reads and reconnects on its own thread and hands `ChatEvent`s to a
   `ChatSink`: `Message`, `MessageDeleted(ProviderId)`,
   `UserCleared(ProviderId)`, `ChatCleared`, `Status(ChatStatus)`
   (`Connecting`, `Joined`, `Reconnecting { attempt, cause }`,
   `Failed`). Dropping the connection stops the thread and waits for it,
   unless dropped from that thread itself. Errors (`ChatError`) never
   carry a channel name or a text.
2. **Moderation keeps the place.** Messages carry the provider's message
   identifier and the author's user identifier (`ProviderId`, opaque, at
   most 128 bytes, `Debug` prints its size only). A deletion marks the
   matching messages of that platform deleted and drops their content;
   they stay in the history so the list does not jump and the UI can say
   a message was removed. A whole-chat clear applies to the platform's
   messages: messages do not carry their channel (ADR-0087), so with two
   channels on one platform joined, a clear in one also clears the
   other's. Accepted for now; tagging messages with the channel is left
   for when two channels of one platform are a real case.
3. **Filters.** Besides platform and text: a user part (whole display
   name, Unicode lower case, a leading `@` ignored) and a links part
   (any, only with a link, only without). A link is `http://`, `https://`
   or `www.` followed by a non-space character; bare host names are not
   detected (that would need a list of top-level domains). Nothing is
   parsed, opened or fetched.
4. **Sanitizing at drawing time (amends ADR-0087 decision 2).** The
   history still keeps what the provider sent. Whoever draws chat text
   uses `chat::sanitize::display_text`, and the service's
   `ChatView::lines` gives every message already passed through it
   (`ChatLine`, names cut to 40 characters, content to 500). It drops C0
   and C1 controls and DEL and turns line breaks, tabs and the Unicode
   line and paragraph separators into one space (one line per message);
   drops the bidirectional embeddings, overrides and isolates (U+202A to
   U+202E, U+2066 to U+2069) but keeps right-to-left letters and the
   implicit marks; drops U+FEFF and U+FFF9 to U+FFFB; keeps zero-width
   joiners; keeps at most two combining marks after a character in the
   main combining blocks; cuts with an ellipsis. Markup stays literal:
   no drawing surface of Open Record interprets it, and escaping would
   show the escapes.
5. **Outgoing rate limit.** `ChatService::send` composes the message
   (ADR-0087), then for each selected target checks that its chat is
   joined, that the provider lets Open Record write, the provider's
   length, and a per-channel `RateLimiter` (a sliding window: at most N
   messages in any window, the time passed in), then hands the text to
   the adapter. Only messages the adapter accepted count. Each target's
   outcome is reported; a refusal names how long to wait. Sent messages
   are not added to the history; providers that echo them deliver them
   like any other.
6. **Twitch over IRC with TLS, read-only.** The adapter connects to
   `irc.chat.twitch.tv:6697` with rustls and the operating system's
   verifier (the TLS configuration of ADR-0023, no new dependency),
   logs in as `justinfan` and five digits with no password, requests the
   `twitch.tv/tags` and `twitch.tv/commands` capabilities, joins the
   channel after the welcome, answers `PING`, and maps `PRIVMSG` (tags,
   badges, colour, emote positions in code points, `/me`), `CLEARMSG` and
   `CLEARCHAT` to events. It reconnects at once on `RECONNECT` and with a
   doubling wait (1 s to 60 s) after a failure; a refused certificate or
   login stops it for good, and there is no plain-IRC fallback. Lines
   over 16 KiB are dropped whole; channel names are 1 to 25 of `a-z`,
   `0-9`, `_`, so no IRC command can be smuggled in. Writing needs a
   sign-in with a chat scope (ADR-0189), not wired: the adapter is
   read-only. Emote pictures are not referenced yet.
7. **Platform matrix.** `docs/accounts/chat-providers.md` lists, per
   platform, what the official API allows to read and write and what is
   not available. It was written without reading the platforms' pages
   and marks each point to verify.

## Options considered

### Sanitizing on receipt

- Pros: every consumer gets safe text without care.
- Cons: loses data, and ADR-0087 rejected it for that reason; what is
  safe depends on where text is drawn.
- Rejected: sanitize where text is drawn, with one shared function and a
  ready-made projection (`ChatLine`).

### Removing deleted messages from the history

- Pros: nothing of the content or the slot remains.
- Cons: the list jumps under the reader; the UI cannot say "message
  deleted"; identifiers of the history would no longer be consecutive.
- Rejected: content dropped, slot kept.

### A token bucket for the rate limit

- Pros: constant memory.
- Cons: providers state their caps as "N messages per period", and a
  bucket refilling continuously lets through more than N in some
  windows.
- Rejected: a sliding window over the last N send times (memory bounded
  by N).

### EventSub over a WebSocket for Twitch

- Pros: Twitch's newer interface for chat.
- Cons: needs a user access token; no WebSocket client in the
  dependencies.
- Deferred: IRC reads anonymously over TLS with what the build has.

### A new crate for chat adapters

- Pros: a clear boundary.
- Cons: the streaming crate already holds the TLS configuration and the
  test certificate authority; a new crate would duplicate them or need
  them made public.
- Rejected for now: `openrecord_streaming::chat`.

## Consequences

- The UI draws `ChatView::lines`, never raw message strings.
- Adapters must answer within a fraction of a second to a stop, and must
  not wait for their own thread when dropped from it.
- Twitch chat is read against a server in the test process only; it has
  not been run against Twitch.
- Follow-up: wire a `TwitchChat` in the desktop app for the destinations
  marked Twitch; writing after sign-in; emote pictures and avatars with a
  loading policy; YouTube polling within its quota; the chat dialog and
  the on-stream widget; checking `docs/accounts/chat-providers.md`
  against each platform's documentation.

## Compliance and license notes

No new dependency (rustls, rustls-platform-verifier and the test
certificate generator were already used by the streaming crate). No
network outside the loopback interface in tests. No credentials: the
Twitch login is anonymous.
