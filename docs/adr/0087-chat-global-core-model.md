# ADR-0087: Chat Global core model

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-21
- **Authors:** BuuDevOff
- **Related:** `TASK.md` section 10 (unified Chat Global, provider title,
  outgoing destination selector); ADR-0002 (hexagonal architecture),
  ADR-0014 (destinations and the platform catalog).
- **Code:** `crates/domain/src/chat.rs` and `crates/domain/src/chat/`
  (`ChatMessage`, `ChatHistory`, `ChatFilter`, `ChatTitle`,
  `OutgoingSelector`, `limits`), `crates/application/src/services/chat.rs`
  (`ChatService`).
- **Supersedes / superseded by:** none

## Context

Chat Global shows the chats of every linked channel in one list, with a
platform badge per message, and lets the user write to some of those
chats. The provider adapters (Twitch, YouTube, Kick, ...) and the chat UI
are not written yet; they need a shared model first. Chat content is
written by strangers and is hostile by default: it may carry markup,
format strings, terminal escapes, bidirectional overrides, or simply be
huge.

## Decision

1. **Message model.** A message carries its `PlatformId` (the badge), the
   provider's timestamp as `UnixMillis` (the domain reads no clock), an
   author (display name, optional 0xRRGGBB colour, optional avatar
   `ImageRef`, up to 8 role badges mapped onto `AuthorBadge`) and its
   content as `Segment`s: `Text` or `Emote { code, image }`. Image
   references are opaque strings; the domain never parses or fetches
   them.
2. **Untrusted content is data.** Nothing is interpreted, trimmed,
   escaped or rewritten: control characters and bidi overrides are kept,
   and whoever draws a message draws it as plain text. Only size caps
   apply (`chat::limits`): 2,000 characters and 500 segments per message
   (cut on a character boundary, the message marked truncated), 100
   characters per author name, image references over 2,048 bytes
   dropped rather than cut. `Debug` of a message, author, segment or
   outgoing message prints sizes, never content, so a stray log line
   cannot leak chat text.
3. **Bounded history.** `ChatHistory` holds a fixed, non-zero capacity
   (the service defaults to 1,000, the domain caps any capacity at
   100,000); a push at capacity drops the oldest message and counts it.
   Identifiers increase in arrival order and are never reused by a
   history, even after `clear`.
4. **Filtering is a view.** `ChatFilter` never changes the history. An
   empty platform set means every platform. The text query is trimmed,
   matched as a plain substring (no pattern syntax) in Unicode lower case
   against the content (text and emote codes joined in order) or the
   author's display name; an empty query matches everything.
5. **Title rule.** The chat is named after a provider (`"<Name> Chat"`,
   the name from the platform catalog) only when the platform selection
   holds exactly one provider and the catalog knows it and it is not the
   custom endpoint. No selection (all providers), several providers, or
   an unknown id keep `"Chat Global"`.
6. **Outgoing selector.** Targets are the user's destinations
   (`DestinationId`, platform, channel name, and whether the provider
   lets Open Record write to its chat). Because destination identifiers
   are reused after a removal (`DestinationService`), re-listing keeps a
   selection only for a target listed again with the same platform and
   the same channel that can still be written to, and a new target starts unselected: a message never
   goes to a channel the user did not pick. `compose` refuses an empty
   (whitespace-only) text, a text over 500 characters and an empty
   selection, and otherwise returns the text unchanged with the selected
   targets; its errors never repeat the text.
7. **Service.** `ChatService` keeps history, filter and selection behind
   one mutex, so adapters on their own threads and the UI can share it.
   Its `ChatView` carries the title, the newest N matching messages and a
   revision counter the UI can compare to skip redrawing.

## Options considered

### Messages tagged with the channel as well as the platform

- Pros: two channels on one platform could be told apart.
- Cons: destination identifiers are reused, so a stored id could later
  point at another channel; the task asks for a platform badge.
- Left for the adapter work: a message carries its platform only for now.

### Sanitising text on receipt (strip controls, escape markup)

- Pros: the UI could draw anything without care.
- Cons: what is "safe" depends on the renderer; rewriting loses data and
  gives a false sense of safety to other consumers (the on-stream
  widget, logs).
- Rejected: keep data intact, require plain-text drawing, cap sizes.

## Consequences

- Provider adapters only build `ChatMessage`s and call `receive`; the
  sending side takes an `OutgoingMessage`.
- The UI must draw every string as plain text and must not open image
  references without its own policy (allow-list, size limit).
- Follow-up: provider adapters and the documented read/write matrix, the
  chat dialog UI, the on-stream chat widget, message deletion and
  moderation events, a per-provider outgoing length (providers document
  limits below 500 characters), and rate limiting of outgoing messages.

## Compliance and license notes

No new dependency. No network, no credentials.
