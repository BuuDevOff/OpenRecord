# ADR-0239: Alerts, the alert widget, and the editors of the chat and alert widgets

- **Status:** Proposed
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` section 10 (10.5 the widget editor, 10.6 alert
  widgets and test events); ADR-0232 (the chat widget source and its
  drawing); ADR-0214 (chat providers, sanitizing, rate limits); ADR-0087
  (Chat Global core model); ADR-0026 (scene collection and its file);
  ADR-0139 (text drawn with the system fonts); ADR-0118 (localization).
- **Code:** `crates/domain/src/alert.rs` and `alert/` (`AlertEvent`,
  `AlertQueue`, `AlertCard`, `SecretMask`, `AlertPhrases`);
  `crates/domain/src/source/alert_widget.rs` (`AlertWidget`,
  `AlertAnimation`); `crates/storage/src/scenes/schema.rs` (scene file
  version 10); `crates/application/src/ports/alert.rs`
  (`AlertWidgetRenderer`); `crates/application/src/services/alerts.rs`
  (`AlertService`); `crates/compositor/src/alert_widget.rs`
  (`SystemFontAlertWidget`);
  `crates/ui/src/views/production/scenes/widget_settings.rs` (the
  editors and the test alerts); `crates/ui/src/locale/*_widgets.rs`.

## Context

Section 10 asks for alert widgets (follows, subscriptions, raids,
donations) with preview and test events, and for an editor of the
on-stream chat widget: fonts, colours, opacity, background, spacing,
badges, animations, message lifetime, filters and per-canvas layout.
ADR-0232 made the chat widget a scene source with those settings saved
but not editable. Alerts carry the same untrusted text as chat (names
and messages of strangers), are seen by the audience, can arrive in
bursts (a raid, a wave of follows, a gift of fifty subscriptions), and
must never show a secret.

## Decision

1. **An alert is data from one platform, or a local test.**
   `AlertEvent` holds the platform, the kind (`Follow`, `Subscription`
   with months and whether it was gifted, `GiftedSubscriptions` with a
   count, `Raid` with viewers, `Cheer` with bits, `Donation` with an
   amount in minor units of an ISO 4217 currency), the name and message
   as received (capped at 100 and 500 characters), the time and the
   origin. A test alert (`AlertEvent::test`) carries the sample numbers
   of its kind, no name and no message: the widget draws its own
   placeholder words (`AlertPhrases::test_name`, `test_message`). Its
   `Debug` output gives sizes, never text.
2. **One queue per widget, paced.** `AlertQueue` shows one alert at a
   time for the widget's time, leaves the widget empty for its gap,
   starts at most its number of alerts per minute (the chat
   `RateLimiter`), and keeps at most 50 waiting. While they wait, follows
   of one platform coalesce into one alert that counts them, and gifts
   of subscriptions by one viewer add up. When the queue is full, a
   platform's alert takes the place of the oldest waiting test alert;
   otherwise the new alert is dropped and counted. The queue reads no
   clock.
3. **What is drawn is cleaned, masked, then cut.** `AlertCard::new`
   passes every viewer string through `display_text` (ADR-0214), then
   `SecretMask` (the secrets the composition root gives, such as stream
   keys, and every word shaped like a key or a token: twenty ASCII
   letters, digits or `_-.+/=` with both a letter and a digit, once the
   punctuation around it is set aside), then cuts it (32 characters for a
   name, 140 for a message). Masking before the cut keeps half a secret
   off screen. The name goes into the widget's sentence for the kind in
   one pass, so a name holding `{count}` stays those characters.
4. **The alert widget is a scene source kind.** `SourceKind::AlertWidget`
   holds its size, font, text, accent and background colours, opacity,
   padding, animation (none, fade, slide, pop), the time each alert is
   shown (1 to 60 s), the gap (0 to 60 s), the most alerts per minute (1
   to 60), the kinds shown, whether viewer messages are drawn, and a
   platform filter. The collection checks every range. The scene file
   moves to version 10; version 9 files read unchanged, and the version 9
   fixture was written by the encoder of the commit that introduced it.
5. **Animation is a look per moment.** `AlertAnimation::at(age,
   shown_for)` gives the opacity, the drop and the scale of the card in
   thousandths: in during the first 300 ms (or the first half of a
   shorter alert), out during the last, in full between. A renderer only
   draws a look; the redraw rate is the canvas's.
6. **The alert widget is drawn like the chat widget.**
   `AlertWidgetRenderer` turns the settings, the card and the look into
   one RGBA frame of the widget's size; `SystemFontAlertWidget` writes
   one SVG (background, accent band, platform badge, the sentence in
   bold, the message under it), moved and scaled by the look, drawn with
   `resvg` and the system fonts. Every string is escaped for XML. The CPU
   compositor places the frame like a still image.
7. **`AlertService` holds the queues and never sends anything.** It keeps
   one queue per alert widget of the scenes (`set_widgets`), takes a
   platform's alert for every widget that accepts it (`receive`), a test
   alert for the one widget tested whatever its filters (`test`), and
   gives the card and look of a widget at a time (`shown`, `draw`). It
   has no port out: a test alert cannot reach a platform.
8. **The editors are the item's menu.** As for text sources, each entry
   shows the setting in use and moves to the next value offered: font,
   size, text colour, names in platform colours, background, opacity,
   spacing, badges, message lifetime, messages shown, links filter for
   the chat widget; font, size, colours, accent, background, opacity,
   animation, time shown, gap, alerts per minute, viewer messages and
   one entry per kind for the alert widget. The alert widget's menu
   then sends test alerts, one entry per kind, and offers Skip and Clear;
   they call the `AlertService` the views share. Each change is one undo step of the scene service. Every
   string comes from the catalog, in English and French, the sentences
   drawn on the canvas included. The scene rail's menus stop at 560
   pixels, the smallest window with its margins, and scroll past that:
   an alert widget's menu is taller.
9. **Per-canvas layout is a size per orientation.** Two entries size a
   widget for a landscape or a portrait canvas (a side column or a band
   for the chat, a band for alerts), from the PC canvas's size turned.
   The scene item still has one transform: a layout saved per canvas
   needs canvases to hold their own scene items, which they do not yet.

### What the platforms offer (to verify)

None of these was checked against the platforms' current documentation
for this change; each line must be verified before an adapter is
written, as in `docs/accounts/chat-providers.md`.

| Platform | Follow | Subscription | Gifts | Raid | Cheer / paid message | Donation |
|---|---|---|---|---|---|---|
| Twitch | EventSub `channel.follow` (moderator scope) | IRC `USERNOTICE` `sub`, `resub`; EventSub | `subgift`, `submysterygift` | `USERNOTICE` `raid` | bits on `PRIVMSG`; EventSub `channel.cheer` | none: third-party services |
| YouTube | no live event for a new subscriber | `newSponsorEvent`, `memberMilestoneChatEvent` | `membershipGiftingEvent` | none | `superChatEvent`, `superStickerEvent` | none |
| Kick | webhook `channel.followed` (needs a public endpoint) | webhook | webhook | none known | none known | none |
| Others in the catalog | none known | none known | none known | none known | none known | none |

Donations through Streamlabs, StreamElements or similar services are
their APIs, not the platforms'; none is implemented. No adapter turns a
platform's event into an `AlertEvent` yet.

## Consequences

- Alerts are modelled, paced, sanitized, drawn and tested, and the
  editors change both widgets.
- The menu's test alerts, Skip and Clear need the alert service in the
  services lists of the application and of the views, two files other
  changes held when this was written: they were built and tested in a
  tree of their own and land with those lists. Until then the menu has
  no test alert.
- Not built here, and needed before an alert is seen on stream: the
  scene inputs and the program canvas do not draw alert widgets (they
  say so), the composition root does not create one `AlertService` for
  the views and the canvas, nor give it the stream keys, nor feed it the
  scenes' widgets on each change; no provider adapter produces alerts.
- The scrolling of a menu taller than 560 pixels is set but no test
  scrolls one.
- The catalog still holds `ChatWidgetSettingsSaved`, which the chat
  widget's menu no longer says; it leaves with the next change to the
  chat tables.
- The chat widget's animations are not built: its renderer (ADR-0232)
  draws no time-based look, and adding a setting nothing draws was left
  out. The chat widget's platform filter is saved and checked but not
  editable from the menu.
- The scene file is version 10: an older build refuses a collection
  saved by this one as newer.

## Verification

- `cargo test -p openrecord-domain --lib alert` (event, queue, card,
  secret mask, widget settings and animation).
- `cargo test -p openrecord-application --lib services::alerts`.
- `cargo test -p openrecord-compositor --lib alert_widget` (frames drawn
  with the system fonts and placed by the CPU compositor).
- `cargo test -p openrecord-storage --lib scenes` and `--test upgrade`.
- `cargo test -p openrecord-ui --lib widget_settings` (the menus and
  their headless runs in GPUI's test window).
