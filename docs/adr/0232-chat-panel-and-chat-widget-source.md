# ADR-0232: The chat panel, and the chat widget as a scene source

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` section 10 (10.2 display side, 10.3 title and
  destination selector, 10.4 pinning and hiding, first part of 10.5);
  ADR-0087 (Chat Global core model); ADR-0214 (chat providers,
  sanitizing, rate limits); ADR-0026 (scene collection and its file);
  ADR-0139 (text sources drawn with the system fonts); ADR-0041
  (Production workspace); ADR-0118 (localization).
- **Code:** `crates/ui/src/views/production/chat/` (`ChatPanel`, its
  model and headless tests), `crates/ui/src/views/production/surfaces.rs`
  (pinning), `crates/ui/src/views/production/drawers.rs` (the drawer's
  header); `crates/domain/src/source/chat_widget.rs` (`ChatWidget`),
  `crates/storage/src/scenes/schema.rs` (scene file version 9);
  `crates/application/src/ports/chat.rs` (`WidgetLine`,
  `ChatWidgetRenderer`, `LocalClock`),
  `crates/application/src/services/chat.rs` (`widget_lines`,
  `sync_joined_destinations`); `crates/compositor/src/chat_widget.rs`
  (`SystemFontChatWidget`).

## Context

ADR-0087 and ADR-0214 gave Chat Global a model, a service and a first
adapter, but nothing drew a message: the Production tab's chat drawer
said that this build does not read chat. Section 10 asks for the chat
the streamer reads (one list for every platform, filters, a title that
names a provider only when exactly that provider is selected, a
destination selector for outgoing messages, pinning and hiding) and,
apart from it, a chat drawn on the canvas for the audience, whose look
is saved with the scene.

## Decision

1. **The panel is the chat drawer's body, not a window.** It lives in
   the right rail's dock like the performance panel and the recordings
   library, opened by its button and its shortcut. A detachable window
   is not built: no lane may open new windows now, and the dock keeps
   the chat beside the preview.
2. **Pinning and hiding are the drawer's.** A pinned chat stays in the
   rail above the dock while another drawer opens and closes below it,
   and Escape, which closes the dock, leaves it open. Hiding it (its ×,
   its shortcut) also unpins it. The pin lasts for the session: the
   workspace port is frozen, so it is not saved with the layout.
3. **The panel reads the chat service and draws sanitized lines only.**
   Each row comes from a `ChatLine` (ADR-0214): no control character,
   no bidirectional override, capped. Rows show the platform's badge
   (the catalog's mark or monogram), the time, the author in the colour
   the platform gives, and the message; a removed message keeps its
   place and says "Message removed". Emotes are drawn as their code in
   the accent colour: there is no emote image cache, and nothing is
   fetched to draw a message. Element identifiers carry indexes only,
   never content; only the accessible label of a row repeats it, for
   screen readers.
4. **The list is bounded twice.** The history keeps 1000 messages
   (ADR-0087); the panel lists the newest 200 the filter accepts and
   says so when it is full. New messages scroll the list to the bottom
   only when it was at the bottom.
5. **The panel asks, the service does not call.** While it is drawn,
   the panel asks the service for its revision every 250 ms and reads
   the view again on a change; it also reads it as the drawer opens.
   Once a redraw it asked for is not drawn (the drawer is hidden), it
   stops asking until drawn again. A hidden chat therefore reads one
   revision number every 250 ms until the next change arrives, and
   nothing after it.
6. **Title and filters.** The title follows `ChatTitle` (ADR-0087) and
   is said through the catalog: "Chat Global", or "Twitch Chat" /
   "Chat Twitch" when exactly Twitch is selected. Platform chips list
   every platform of the joined chats and of the messages; a text field,
   a user field and the links choice complete the filter.
7. **Destination selector.** The destinations are listed as targets on
   the background executor when the panel is built and whenever the
   joined chats change. A target can be chosen only when its channel's
   chat is joined through a provider that writes
   (`ChatService::sync_joined_destinations`); one that cannot is listed,
   said "Read only", and never chosen. Sending reports, per channel,
   why it did not take the message, the rate limit's wait in whole
   seconds rounded up; the field is emptied once a channel took it.
8. **Time zone.** The panel draws times as the wall clock through a
   `LocalClock` port. Without one (the in-memory services), it draws
   UTC and says "UTC".
9. **The chat widget is a scene source kind.** `SourceKind::ChatWidget`
   holds the widget's size, font family and size, text colour, whether
   author names keep their platform's colour, background colour and
   alpha, opacity, spacing, padding, badges, message lifetime, how many
   messages are drawn and a filter by platform and links. Settings are
   integers so the kind stays `Eq + Hash`; the collection checks every
   range, the platform identifiers included, since a scene file is
   untrusted. The scene file moves to version 9; version 8 has no chat
   widget and reads unchanged. A removed message is never drawn on the
   canvas.
10. **Which messages a widget draws is pure.** `ChatWidget::visible`
    takes the history and the time and keeps the newest messages its
    filter accepts that are younger than its lifetime; `next_expiry`
    says when the drawing changes on its own. `ChatService::widget_lines`
    gives them sanitized, with the revision they were read at, whatever
    the panel's filter is.
11. **The widget is drawn like text sources.** `ChatWidgetRenderer`
    turns the settings and the lines into one RGBA frame of the
    widget's size; `SystemFontChatWidget` writes one SVG (background,
    then one line per message from the bottom up, each with its
    platform's badge, the author in bold and the message) and draws it
    with `resvg` and the system fonts at the widget's opacity. Every
    string is escaped for XML and stripped of what XML cannot carry, so
    a message cannot add an element. The CPU compositor places the
    frame like a still image. Messages are not wrapped yet; a line wider
    than the widget is cut at its padding.

## Consequences

- The real application shows no message yet: no provider is joined by
  the composition root, and the services' chat is the in-memory one.
  Joining the Twitch adapter (ADR-0214) for the linked channels, a
  `LocalClock` over the system's time zone and handing the chat to the
  program canvas belong to the app-wiring lane.
- The scene inputs report a chat widget added from the Sources menu as
  not drawn on the canvas yet. The tests show that the renderer's frame
  composites as a layer on the CPU compositor, not that a scene holding
  the source draws it: feeding the scene inputs from the chat service,
  drawing again on a new revision or at `next_expiry`, is the next
  step.
- Not built here: the detachable chat window, avatars, emote images,
  author badges in the panel, the widget editor (fonts, colours and the
  rest are saved but not yet editable), animations, per-canvas layouts
  and alert widgets.
- The scene file is version 9: an older build refuses a collection
  saved by this one as newer.
