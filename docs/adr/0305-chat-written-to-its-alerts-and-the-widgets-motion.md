# ADR-0305: Chats written to, their alerts, and the chat widget's motion and tall-canvas layout

- **Status:** accepted (2026-12-23, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` section 10; ADR-0214 (chat providers, rate
  limits), ADR-0232 (chat panel and widget), ADR-0239 (alerts and widget
  editors), ADR-0255 (chat joined in the app), ADR-0280 (chat pictures),
  ADR-0189 and ADR-0253 (platform sign-in), ADR-0026 (scene file and
  render list).
- **Code:** `crates/application/src/ports/chat.rs` and `chat/sign_in.rs`
  (`ChatSignIns`, `ChatEvent::Alert`, `ChatEvent::NotSent`),
  `crates/application/src/services/chat/sign_ins.rs`
  (`DestinationSignIns`), `crates/application/src/services/alerts.rs`
  (`AlertService::watch`, `read_secrets_with`),
  `crates/application/src/services/scene_sources/inputs/` (`alert_widget.rs`,
  `chat_widget.rs`, `drawer.rs`); `crates/streaming/src/chat/twitch.rs`
  and `twitch_alerts.rs`; `crates/updates/src/chat_api/` (`YouTubeChat`,
  `KickChat`); `crates/domain/src/source/chat_widget.rs`
  (`ChatAnimation`, `PortraitPlace`); `apps/desktop/src/chat_wiring.rs`.

## Context

Chat Global read Twitch only and wrote nowhere, no platform's
subscription or raid reached an alert widget, and an alert widget was
drawn on no canvas. The chat widget had no animation, and one size for
every canvas. ADR-0253 gave the app accounts linked to destinations,
which writing needs.

## Decision

1. **What a chat allows is asked per channel.** `ChatProvider` gains
   `capabilities_in(channel)`, which says what the account linked to that
   channel allows; it may read the credential store, never the network. A
   chat already joined is joined anew when the answer changed, so linking
   an account and opening the chat again is enough to write.
2. **Adapters get a sign-in, never a store.** `ChatSignIns` tells whether
   an account whose sign-in asks for given scopes is linked, gives its
   token (refreshed when due), and is told of a refused one.
   `DestinationSignIns` answers from the accounts of the enabled
   destinations. A token is asked for afresh once, then given up.
3. **A send returns at once.** The adapter takes the message and sends it
   from its own thread; one that does not reach the chat is reported with
   `ChatEvent::NotSent`, and the panel says so until the next message.
4. **Twitch** logs in over the same IRC connection with the account's
   token when its sign-in asks for `chat:read` and `chat:edit`. Twitch
   sends a client none of its own messages: the `USERSTATE` that follows
   one shows it was taken, and the message is then shown. Refused twice,
   the token is left and the chat read anonymously.
5. **YouTube** is read and written through the Data API v3 with the
   account's token: the stream on air gives the chat, whose pages are
   polled no faster than YouTube asks nor than every five seconds, as each
   page costs some of the app's daily quota. A used-up quota stops the
   chat and says so. Before the stream the panel says the chat opens with
   it.
6. **Kick** is written to only: its API hands an app the messages of a
   chat through a public web server, which a desktop app is not. The panel
   says so. Kick streams with a key, but its sign-in may now be set up
   and connected for the chat (`PlatformInfo::offers_sign_in`).
7. **YouTube and Kick are offered once set up.** Without a sign-in in
   `oauth-providers.json` their adapters are not there, so nothing in the
   panel asks for a sign-in that cannot be made.
8. **Alerts come from the chat adapters**: on Twitch subscriptions, gifts
   (a group counted once), raids and cheers; on YouTube paid messages,
   memberships and gifted ones, except those of the first page, which are
   from before the chat was joined. Twitch reports no follow in chat.
9. **A platform's alert is queued only for a widget something draws.** An
   input drawing an alert widget holds an `AlertWatch`; a widget of a
   scene off the air takes no platform alert, or its scene would come on
   with alerts long gone. The preview and every canvas show the same
   alert at the same time.
10. **The stream keys are read as the chats are joined**, on the same
    background thread, for the mask of ADR-0239; launching the app reads
    none. A key changed while the chat stays joined is masked from the
    next opening on, and by its shape until then.
11. **Widgets are drawn by one helper thread each**, one drawing at a
    time, kept between two, so that an animation starts no thread per
    frame. An alert is drawn each frame while it comes in or goes, once
    while it stays; a still chat costs a revision number per poll.
12. **A message comes in and goes** (none, fade, slide) in 300 ms, from
    the moment the widget first sees it: a platform's clock and ours
    differ, so the time it was sent does not say when it came. It goes
    during the last 300 ms of its lifetime; one pushed out by newer ones
    leaves at once.
13. **A chat widget may have a place of its own on canvases taller than
    wide**: the top, the middle or the bottom, nine tenths of the width
    and a third of the height. The render list puts it there instead of
    where its item is; on any other canvas the item decides. A place is a
    choice, not pixels, so one setting fits every tall canvas. The scene
    file goes up one version for both settings.

## Options considered

- **EventSub over a WebSocket for Twitch.** Reads and gives follows, but
  needs a WebSocket client, a new dependency, and an account even to read.
  Not taken now.
- **YouTube's streamed list (gRPC).** Cheaper on the quota; needs a gRPC
  client. Not taken now.
- **A layout per canvas on every scene item.** The general answer; it
  changes the scene model for every source. The widget's own place does
  what the chat widget's editor asks and does not stand in its way.

## Consequences

- Nothing here has met a real platform. The endpoints, scopes and limits
  of YouTube and Kick, and Twitch's authenticated login and notices, were
  written from what the author knew; `docs/accounts/chat-providers.md`
  marks what to verify. Writing needs the owner's app registrations.
- Facebook's chat API needs a review of the app by Meta and is not
  implemented; the other platforms have no chat API known to the author.
- YouTube at five seconds a page can use up the default daily quota
  during a long stream; the owner can ask Google for more.
- An older build refuses a scene file written by this one as newer.
- The alert widget keeps one place for all canvases.

## Verification

- `cargo test -p openrecord-application --lib -- chat alert drawer inputs::chat_widget accounts`
- `cargo test -p openrecord-streaming --lib -- chat` and
  `--test twitch_chat` (a scripted IRC server over TLS on the loopback).
- `cargo test -p openrecord-updates --lib -- chat_api` (an API server on
  the loopback).
- `cargo test -p openrecord-domain --lib -- chat_widget render`,
  `cargo test -p openrecord-storage --lib -- chat_widget oauth_providers`,
  `cargo test -p openrecord-compositor --lib -- chat_widget`,
  `cargo test -p openrecord-ui --lib -- production::chat widget_settings`,
  `cargo test -p openrecord-desktop --bin openrecord -- chat_wiring`.
