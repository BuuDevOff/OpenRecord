# ADR-0255: Chat joined in the app when the user opens it

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` section 10; ADR-0087 (Chat Global core model);
  ADR-0214 (chat providers, the Twitch adapter); ADR-0232 (the chat
  panel and the chat widget source); ADR-0239 (alerts).
- **Code:** `crates/application/src/services/chat/joining.rs`
  (`ChatService::join_destinations`, `JoinReport`);
  `crates/ui/src/services.rs` (`UiServices::chat_providers`);
  `crates/ui/src/views/production/chat/mod.rs` (`ChatPanel::opened`);
  `crates/platform/src/clock.rs` (`utc_offset_minutes`) and
  `clock/win32.rs`; `apps/desktop/src/chat_wiring.rs` (`with_chat`,
  `SystemLocalClock`);
  `crates/application/src/services/scene_sources/inputs/chat_widget.rs`
  (`ChatFeed`, `ChatPorts`), `program_canvas.rs`
  (`ProgramCanvas::with_chat`). Tests: `chat/joining_tests.rs`,
  `crates/ui/src/views/production/chat/join_tests.rs`,
  `crates/streaming/tests/chat_in_app.rs` (loopback TLS IRC server),
  `apps/desktop/src/chat_wiring_tests.rs`, `inputs/chat_widget_tests.rs`,
  the clock tests of `crates/platform/src/clock.rs`.

## Context

ADR-0232 built the chat panel over `ChatService`, and ADR-0214 an
anonymous, read-only Twitch adapter, but the shipped app joined no chat:
the composition root never handed the adapter to anything, the panel
drew an empty history, timestamps were drawn in UTC, and a chat widget
added to a scene was reported as not drawn. Joining a chat opens a TLS
connection to the platform; the startup must stay light and must not
contact a platform the user did not ask for.

## Decision

1. **Joining is the user's act.** `ChatService::join_destinations`
   joins the chat of each enabled destination whose platform has a
   provider (once per channel, names compared without case), and leaves
   the chats of those platforms that no enabled destination names any
   more. Chats of platforms without a provider here are left alone. The
   chat panel calls it, on the background executor, only from
   `ChatPanel::opened`, that is when the user opens the chat drawer
   (button or shortcut). Building and drawing Production joins nothing;
   the drawer is not open at launch, except in debug builds with the
   `OPENRECORD_UI_DEMO` switch, which opens it without joining. A
   destination added or turned off is taken into account at the next
   opening. There is no per-destination chat switch.
2. **The providers are a field of the views' services.**
   `UiServices::chat_providers` lists them, empty in the in-memory
   services so tests and demos contact nothing. The composition root
   (`chat_wiring::with_chat`) keeps the services' one `ChatService` and
   gives the Twitch adapter with its default configuration (TLS to
   Twitch's chat server, anonymous). The chats end with the process.
3. **Nothing is written to Twitch.** The adapter reads anonymously, so
   its destinations are listed as read-only targets; a send reaches no
   server. Sending stays the user's act through the panel's field and
   button, under each provider's rate limit (ADR-0214); it matters once
   a provider that writes exists.
4. **Timestamps follow the system time zone.**
   `openrecord_platform::clock::utc_offset_minutes` converts the instant
   with `SystemTimeToTzSpecificLocalTime` on Windows (daylight saving
   included) and is unknown elsewhere; the desktop's `SystemLocalClock`
   is the `LocalClock` of the views.
5. **Chat widgets are drawn from the chat.** Scene inputs given
   `ChatPorts` (the chat, the widget renderer and a wall clock) draw a
   chat widget on a helper thread, one drawing at a time, again when the
   chat's revision changes or a message reaches the widget's lifetime.
   A poll in between reads one revision number. Inputs without them say
   the widget is not drawn. `ProgramCanvas::with_chat` gives them to a
   program canvas.

## Consequences

- The real application reads Twitch chat once the user opens the chat:
  the loopback test shows a message of an enabled destination reaching
  the panel's lines and the widget's lines, and the composition test
  shows that composing the services contacts no server.
- Not done here: alerts fed from chat. The Twitch adapter drops
  `USERNOTICE` (subscriptions, raids) and the bits of cheers, alert
  widgets are not drawn on the canvas yet, and the stream keys are not
  given to the alert service's mask; feeding provider alerts waits for
  those.
- Not wired yet: the desktop's program canvases (Record, Go Live) are
  built in files other changes held, so they do not call
  `ProgramCanvas::with_chat` yet, and the preview stage is built by the
  preview's own service, which this change does not touch. Until both
  are given the chat, a chat widget in a scene is reported as not drawn
  in the app; the scene inputs' tests show the drawing itself.
- Joining waits for the user; a chat already open keeps its connection
  until the destination is turned off or the app closes, even with the
  drawer hidden, as the reading stops but the history keeps filling.
