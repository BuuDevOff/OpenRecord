# Chat providers: what each platform's official API allows

Chat Global (`TASK.md` section 10) reads the chats of the user's channels
and can write to some of them. This page lists, for each platform in the
catalog (`crates/domain/src/platform.rs`), what its **official** API
lets a desktop app read and write in a live chat, and what is not
available. Open Record uses official, documented interfaces only: no
scraping of web pages, no private or reverse-engineered endpoints, no
browser automation.

> **To be checked by the owner.** The access rules, scopes, quotas and
> limits below are what the author knew of each platform's developer
> documentation. **None of those pages was read for this change** (no
> network was used). Every line marked *to verify* must be checked
> against the platform's current documentation before an adapter is
> shipped, and the date of that check written here. The Twitch, YouTube
> and Kick adapters have been run against servers in the test process
> only, never against the platforms.

## What exists in Open Record

| Platform | Read | Write | Code |
|---|---|---|---|
| Twitch | Anonymous read over IRC with TLS | With a linked account whose sign-in asks for `chat:read` and `chat:edit` | `crates/streaming/src/chat/` (ADR-0214, ADR-0305), tested against a loopback IRC server only |
| YouTube | With a linked account, polled | With a linked account | `crates/updates/src/chat_api/youtube.rs` (ADR-0305), tested against a loopback server only |
| Kick | Not available to a desktop app | With a linked account | `crates/updates/src/chat_api/kick.rs` (ADR-0305), tested against a loopback server only |
| Every other platform | Not available or not implemented, see below | The same | none |

An account is linked to a destination in Settings > Accounts, once the
platform is set up in `oauth-providers.json` ([OAuth](oauth.md)). YouTube
and Kick do not appear in the chat before that.

The shared model (message, badges, emotes, deletions, filters, the
sanitizer, the outgoing rate limit) and the `ChatProvider` port are
described in ADR-0087 and ADR-0214.

## Per platform

### Twitch (`twitch`)

- **Read, anonymous.** IRC at `irc.chat.twitch.tv`, port 6697 with TLS
  (6667 without, not used), nick `justinfan` followed by digits, no
  password. Capabilities `twitch.tv/tags` (message id, user id, display
  name, colour, badges, emote positions, sent time) and
  `twitch.tv/commands` (`CLEARCHAT`, `CLEARMSG`, `RECONNECT`, `NOTICE`,
  `ROOMSTATE`, `USERNOTICE`). Implemented. *To verify:* that anonymous
  read is still documented and allowed, the host and port, and that emote
  positions count Unicode code points of the text without the `/me`
  wrapper.
- **Read, other transports.** EventSub `channel.chat.message` over a
  WebSocket, with a user access token (`user:read:chat`). Not
  implemented. *To verify:* whether Twitch documents IRC as being
  replaced by EventSub for chat, and by when.
- **Write.** IRC `PRIVMSG` with an OAuth token holding `chat:edit`, or
  the Helix "Send Chat Message" endpoint with `user:write:chat`. The first
  is implemented: `PASS oauth:<token>`, the channel's name as the nick,
  and the `USERSTATE` after a message as the sign that Twitch took it.
  *To verify:* scopes, which transport Twitch recommends, and that notices
  that refuse a message have a `msg-id` starting with `msg_`.
- **Limits** (*to verify*): 500 characters per message; 20 messages per
  30 seconds for an ordinary account in a channel, 100 per 30 seconds
  where the account is a moderator, VIP or the broadcaster; a short lock
  of the account when passed. Open Record's limiter (ADR-0214) takes the
  numbers from the adapter.
- **Moderation events.** `CLEARMSG` (one message, tag `target-msg-id`),
  `CLEARCHAT #channel :login` (a user's timeout or ban, tag
  `target-user-id`), `CLEARCHAT #channel` (whole chat). Implemented, for
  the alerts a message made too.
- **Alerts.** `USERNOTICE` for subscriptions (`sub`, `resub`), gifts
  (`subgift`, `submysterygift`) and raids (`raid`), and the `bits` tag of
  a cheer. Implemented. *To verify:* the `msg-param-*` tag names. Follows
  need EventSub with a signed-in moderator: not implemented.
- **Emote pictures** come from `static-cdn.jtvnw.net` by the emote's
  identifier, once the user turned them on (ADR-0280). *To verify.*
- **Not available or not done:** third-party emotes (BTTV, FFZ, 7TV are
  not Twitch APIs), avatars (need a Helix users lookup with a token).

### YouTube (`youtube`)

- **Read.** YouTube Data API v3: the live chat id from
  `liveBroadcasts.list` (or the video's `liveStreamingDetails`), then
  `liveChatMessages.list` polled at the `pollingIntervalMillis` the
  server returns, or the server-streaming `liveChatMessages.streamList`.
  Needs an API key (public broadcasts) or an OAuth token. Implemented:
  the signed-in channel's active broadcast, then `list`, at least five
  seconds apart. *To verify:* quota cost of each call against the default
  daily quota, and whether `streamList` is generally available.
- **Write.** `liveChatMessages.insert` with OAuth
  (`youtube.force-ssl` or `youtube` scope). Implemented. *To verify:*
  scope and quota cost.
- **Moderation events.** Deleted messages and banned users appear as
  message types in the list (`messageDeletedEvent`, `userBannedEvent`).
  Implemented. *To verify.*
- **Alerts.** Super Chats, Super Stickers, new and renewed memberships
  and gifted ones, as message types of the list. Implemented. *To
  verify.* The API reports no new free subscriber in the chat.
- **Avatars** come from `yt3.ggpht.com`, once the user turned them on. *To
  verify:* that authors' pictures are always on that host.
- **Limits** (*to verify*): 200 characters per message; the daily quota
  bounds how often the chat can be polled, so a full-day stream may not
  be readable at the server's polling interval with the default quota.

### Kick (`kick`)

- **Read.** Kick's public API delivers chat messages as webhook events
  (`chat.message.sent`) to an HTTPS endpoint registered by the app. A
  desktop app has no public endpoint, so reading needs a relay server
  Open Record does not run: **not available** to Open Record as built.
  The WebSocket the Kick website uses is not a documented public API and
  is not used. *To verify:* whether Kick has added a documented
  client-side transport.
- **Alerts.** Follows, subscriptions and gifts are webhook events too, so
  they are **not available** for the same reason.
- **Write.** `POST /public/v1/chat` with a user token holding
  `chat:write`, naming the channel by its identifier, which
  `GET /public/v1/channels` gives with `channel:read`. Implemented. *To
  verify:* scopes, endpoints, the 500-character limit and rate limits.

### Facebook (`facebook`)

- **Read.** Graph API comments of a live video
  (`/{live-video-id}/comments`, polled), or the Server-Sent Events
  endpoint for live comments (`streaming-graph.facebook.com`), with a
  Page or user token. Needs app review for the permissions, which the
  owner must ask Meta for. Not implemented. *To verify:* permissions (`pages_read_engagement`,
  `pages_read_user_content` or their current names) and whether the
  streaming endpoint is still offered.
- **Write.** `POST /{live-video-id}/comments` as the Page. Not
  implemented. *To verify.*

### Instagram (`instagram`)

- **Read.** The Instagram Graph API (professional accounts) lists live
  media and offers a `live_comments` webhook; webhooks need a public
  endpoint, so reading is **not available** to a desktop app without a
  relay. *To verify:* whether a polling read of live comments exists.
- **Write.** No documented way to comment on a live broadcast as the
  broadcaster, as far as the author knows. **Not available.** *To
  verify.*

### TikTok (`tiktok`)

- **Read and write.** No public API for LIVE chat. TikTok LIVE events are
  offered to approved partners only; the libraries that read TikTok LIVE
  chat use undocumented endpoints and are not used. **Not available.**
  *To verify.*

### X (`x`)

- **Read and write.** No documented API for the chat of a live broadcast
  (Media Studio Producer streams). **Not available.** *To verify.*

### LinkedIn (`linkedin`)

- **Read and write.** Live events are created through partner tools; no
  public API for live comments is known to the author. **Not
  available.** *To verify.*

### Platforms with no chat API known to the author

Steam (`steam`), Vimeo (`vimeo`), Dailymotion (`dailymotion`), Mixcloud
(`mixcloud`), Telegram (`telegram`: a live stream in a channel or group
has no API for its comments; a bot can read and write group messages,
which is a different feature), Huya (`huya`), Douyu (`douyu`), Sina Weibo
(`sinaweibo`), Niconico (`niconico`), Odnoklassniki (`odnoklassniki`):
**not available** until each is checked. *To verify one by one*: some
of them document chat or comment APIs in their own developer portals
that the author did not know.

### Relays and self-hosted servers

- **Restream (`restream`).** Restream's API offers a chat WebSocket that
  merges the chats of the platforms it relays to, with an OAuth token.
  Not implemented. *To verify:* scope, and whether it allows writing.
- **Owncast (`owncast`).** A self-hosted server with a documented chat
  WebSocket and an integrations API (access token) for sending. Not
  implemented. *To verify against the server's version.*
- **Amazon IVS (`amazon-ivs`, `amazon-ivs-real-time`).** IVS Chat is a
  separate AWS service: rooms, chat tokens created by the account's
  backend, and a WebSocket. A desktop app would need AWS credentials or a
  backend to create tokens. Not implemented.
- **Cloudflare Stream (`cloudflare`)** and **Custom (`custom`).** No
  chat. The custom endpoint never renames the chat (ADR-0087).

## Rules every adapter follows

- Official, documented interfaces only; a platform without one is listed
  as not available rather than worked around.
- Read-only unless the user signed in with a scope that allows writing;
  writing goes through `ChatService::send`, which checks the provider's
  length cap and rate limit before the adapter is called.
- TLS with certificate verification and no fallback to plain text.
- No message, author, channel name, user identifier or token in logs,
  errors or `Debug` output.
- Chat content is untrusted: stored as received, drawn through
  `chat::sanitize::display_text` (ADR-0214).
- A token goes to its own platform only, is asked for afresh once when the
  platform refuses it, and is never sent over a redirect.
