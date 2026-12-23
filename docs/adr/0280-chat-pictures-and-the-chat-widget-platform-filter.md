# ADR-0280: Chat pictures read once turned on, and the chat widget's platform filter

- **Status:** accepted (2026-12-23, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` section 10 (10.2 avatars and emotes, 10.5 the
  widget editor's filters); ADR-0087 (Chat Global core model); ADR-0214
  (chat providers, sanitizing); ADR-0232 (the chat panel and the chat
  widget source); ADR-0239 (the widget editors); ADR-0255 (chat joined
  in the app); ADR-0036 and ADR-0189 (the HTTPS client of
  `openrecord-updates`).
- **Code:** `crates/application/src/ports/chat/pictures.rs`
  (`PictureFetcher`, `NoPictures`);
  `crates/application/src/services/chat/pictures.rs` and `pictures/`
  (`ChatPictures`, `ChatPicture`, `PictureSettings`),
  `crates/application/src/services/chat.rs` (`ChatService::pictures`,
  `ChatService::read_pictures_through`);
  `crates/updates/src/chat_pictures.rs` (`HttpsPictureFetcher`);
  `crates/streaming/src/chat/twitch_events.rs` (`emote_picture`,
  `TWITCH_PICTURE_HOST`); `crates/ui/src/views/production/chat/`
  (`pictures.rs`, the panel's switches); `apps/desktop/src/chat_wiring.rs`;
  `crates/ui/src/views/production/scenes/widget_settings/platforms.rs`.

## Context

The chat panel drew emotes as their codes and no avatar: ADR-0232 kept
no picture and fetched nothing. Section 10 asks for avatars and emotes,
with avatars fetched only when the user turned them on, cached and
capped in size. A picture reference comes from a provider and, through
it, from strangers: reading one tells a server that this user is
reading this chat, a reference may name any host, a server may send a
huge or hostile file, and a burst of messages may reference hundreds of
pictures. GPUI's `img` also reads a URL given as a string with its own
HTTP client, past any check of ours.

ADR-0239 left the chat widget's platform filter saved and checked but
not editable from its menu.

## Decision

1. **Off until the user turns them on, per kind.** `PictureSettings`
   holds two switches, emote pictures and avatars, both off when the
   app starts. The chat panel shows them under its filters with a
   sentence saying that, turned on, pictures are loaded from the
   platform's servers. While a kind is off nothing of it is read,
   queued or drawn; turning it off drops its waiting reads. The choice
   lasts for the session: it is not saved, so every start reads
   nothing until the user asks again (the preferences port was left as
   it is).
2. **One read per reference, off the UI and chat threads.**
   `ChatPictures::picture` answers from the cache at once and queues a
   picture it does not hold. At most four helper threads read the
   queue through the `PictureFetcher` port; they start with the first
   queued picture and end once the queue is empty, so nothing runs
   while both kinds are off. At most 256 pictures wait; past that a
   picture is asked for again at a later drawing. A reference that
   failed is remembered (at most 1024): one the server refused, or that
   failed the checks, is not read again while the app runs; one whose
   server could not be reached is read again after a minute. Each answer
   raises a revision the panel polls with the chat's own, so a picture
   is drawn at the panel's next poll.
3. **Checked before anything decodes.** A picture is at most 256 KiB
   and must be a PNG whose `IHDR` gives sides of at most 256 pixels,
   read from the bytes alone; anything else is a failure. A decoder
   therefore never allocates more than a small square. Only PNG is
   taken: Twitch's static emotes are PNG, and an animated GIF's frame
   count is not bounded by its size.
4. **A bounded cache.** At most 512 pictures and 16 MiB, the least
   recently drawn dropped first.
5. **The pictures belong to the chat.** `ChatService` holds them, read
   through `NoPictures` (nothing) until the composition root names a
   fetcher with `ChatService::read_pictures_through`, so every view that
   reads the chat finds the same cache and the views' services need no
   new field.
6. **The fetcher reads listed hosts only.** `HttpsPictureFetcher`
   lives in `openrecord-updates`, the crate that has the HTTPS client
   (as the sign-in does). It reads only `https://` references whose
   host is one it was built with, compared without case; a reference
   naming a port, a user, a backslash, white space or a control
   character is refused before any request. It follows no redirect,
   sends no cookie or token and a fixed user agent, verifies the server
   with the system's trust store, stops reading past the cap whatever
   the length announced, and gives up after 20 s. The composition root
   gives it Twitch's emote host only. References and answers are never
   logged.
7. **Twitch emotes reference their picture.** The Twitch adapter keeps
   each emote's identifier from the `emotes` tag and references
   `https://static-cdn.jtvnw.net/emoticons/v2/{id}/static/dark/1.0`,
   the static picture for a dark background at the smallest size, only
   for an identifier of ASCII letters, digits and `_` of at most 64
   bytes, so a tag cannot change the host or the path. This address
   follows Twitch's emote CDN as the author knew it; it was not checked
   against Twitch's pages for this change and must be before a release.
8. **GPUI gets bytes, never a reference.** The panel hands GPUI a
   `gpui::Image` built from the checked bytes, kept per reference for
   the rows listed. An emote picture is drawn at the height of a line
   in place of its code, keeps the code as its accessible label, and
   falls back to the code if GPUI cannot decode it; an avatar is drawn
   as a small circle before its author's name.
9. **The chat widget's platform filter is in its menu**, read like the
   chat panel's platform chips: "All platforms" is on while the
   widget's list is empty, which shows every platform (ADR-0232), and
   empties the list again; Twitch, YouTube, Kick, TikTok and Facebook
   (the platforms `docs/accounts/chat-providers.md` describes) each put
   their platform among the only ones shown or take it out. Each change
   is one undo step, saved with the scene in the filter the widget
   already had, so the scene file keeps its version.

## Consequences

- In the shipped app today: the chat holds the pictures, the
  composition root gives it the fetcher for Twitch's emote host, Twitch
  emotes reference their pictures, the panel draws the pictures it holds
  (decision 8), and the chat widget's platform filter is in its menu.
  Nothing reads a picture yet, because the panel's two switches
  (decision 1) are not committed: the localization catalog they need
  three keys in was held by other changes for the whole of this work.
  The drawing is tested in a headless window with the pictures turned
  on through the service (a fake provider's PNG through GPUI's image
  type, the bytes decoding with the decoder GPUI uses, the codes back
  once turned off); the switches were tested on a copy of the tree.
- Nothing was read from Twitch's server for this change.
- Avatars are drawn when a provider references one, but none does yet:
  Twitch's anonymous IRC carries no avatar, and an avatar needs a
  signed-in API call per user. The path is tested with a fake provider
  only.
- The chat widget drawn on the canvas still draws emotes as their
  codes: its renderer draws text with `resvg`, whose raster image
  feature is not enabled here.
- Not built here: saving the picture switches, the chat widget's
  animations and a layout saved per canvas (ADR-0239).

## Verification

- `cargo test -p openrecord-application --lib pictures` (checks, cache,
  queue, caps, settings, with a fake fetcher).
- `cargo test -p openrecord-updates --lib chat_pictures` (a loopback
  HTTP server: hosts, redirects, caps, headers).
- `cargo test -p openrecord-streaming --lib chat` and
  `--test twitch_chat` (emote references).
- `cargo test -p openrecord-ui --lib widget_settings` (the widget
  menu) and `chat::pictures_tests` (the panel's pictures in a headless
  window).
- `cargo test -p openrecord-desktop --bin openrecord chat_wiring`
  (composition: nothing read at start).
