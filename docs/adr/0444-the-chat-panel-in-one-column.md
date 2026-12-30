# ADR-0444: The chat panel in one narrow column

- **Status:** Proposed
- **Date:** 2026-12-30
- **Authors:** BuuDevOff
- **Related:** ADR-0232 (the chat panel), ADR-0280 (emote pictures and
  avatars).
- **Code:** `crates/ui/src/views/production/chat/`
  (`toolbar.rs`, `draw.rs`, `composer.rs`, `picker.rs`),
  `crates/ui/src/locale/emoji.rs`.
- **Tests:** `chat/compose_tests.rs`, and those beside each file.

## Context

The panel is about 265 px wide in its rail. The two search fields, the links, the
platforms, the pictures and their note were always drawn: placeholders and hints
were cut, buttons wrapped on several lines, and few messages were left on screen.
An emoji could only be typed with the keyboard of the system.

## Decision

1. One bar over the messages: the platforms as badges, how many chats are
   connected, a button that opens the search and the links, and one that opens the
   switches of the pictures. One card is open at a time. A mark on the search
   button says that a filter is on. The note of ADR-0280 is drawn with the
   switches, where they are turned on.
2. A message shows its author in a circle, with the badge of the platform at its
   corner. What an author writes within two minutes is one block. The color a
   platform gives to a name is made lighter or darker until its contrast is at
   least 5.5:1 on the panel.
3. The channels, the emoji button, the field and the send button are one card.
4. The emoji picker is part of the app and works offline. It searches the names in
   French and English, whatever the language of the interface. It lists the emoji
   used since the app started and the emotes seen in the chat, which it writes as
   their code. Nothing of it is saved. The font of the system draws the emoji.

## Alternatives

- The emoji panel of Windows: it does not exist on the other systems, does not
  know the emotes of the chat, and covers the app.
- An emoji library: the list is a table of 415 lines, without a dependency.

## Consequences

- An emote sent this way shows as a picture only where the platform lets the
  account use it.
- The emoji are those of the table. Skin tones and flags of countries are not in
  it; they can still be typed or pasted.
