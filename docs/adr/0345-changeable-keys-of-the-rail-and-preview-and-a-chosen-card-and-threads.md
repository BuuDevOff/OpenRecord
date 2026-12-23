# ADR-0345: Changeable keys of the rail and the preview, and a chosen graphics card and threads

- **Status:** Proposed
- **Date:** 2026-12-23
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 11.7 and 7.1c; ADR-0160 (custom shortcuts),
  ADR-0330 (the encoder order and the card that composes), ADR-0324
  (software H.264), ADR-0062 (adapters), ADR-0292 (Settings follows the
  wiring).
- **Code:** `crates/ui/src/views/production/hotkeys/parts.rs`;
  `crates/application/src/ports/graphics_cards.rs`,
  `ports/preferences/processing.rs`,
  `services/encoder_settings/encoder_choice.rs`;
  `crates/gpu/src/d3d11/device.rs` (`AdapterPreference::Adapter`);
  `crates/encoding/src/software_av1.rs`, `media_foundation/backend.rs`;
  `crates/storage/src/preferences/processing.rs`;
  `crates/ui/src/views/settings/processing.rs`;
  `apps/desktop/src/recording/windows/processing.rs` and `prepared.rs`.
- **Supersedes / superseded by:** none. It adds a user's choice before the
  order of ADR-0330.

## Context

Settings > Hotkeys listed the keys of the scenes rail and of the preview
without letting them be changed, and Settings > Advanced listed the number
of threads and the graphics card as coming later. On a computer with two
graphics cards the encoder order picked one, and nothing let the user keep
the other for a game. A software encoder used as many threads as it liked.

## Decision

1. **The rail's and the preview's keys use the model of the tab's
   shortcuts**: one key per action in the same preference, conflicts
   refused with the name of the holder, defaults kept until changed. An
   action that works in several places has one row, and every place, menu
   and tooltip follows it. They stay keys of the window: a key like F2 or
   an arrow held system-wide would be taken from every other program.
   Escape and the keys that move through lists cannot be changed.
2. **A graphics card is saved as its PCI vendor and device numbers and its
   place among the cards of that model.** The identifier Windows gives an
   adapter changes at each start, and a name is not needed to find it
   again. Names are shown, never saved or logged.
3. **The chosen card composes and encodes, alone.** NVENC is tried on it
   if it is NVIDIA's, then its Media Foundation encoder. Without one that
   opens, Microsoft's software encoder encodes what that card composed;
   another card's encoder is never taken behind the user's back. The
   Output page says why.
4. **A card that is gone falls back to Automatic, with words.** The choice
   stays saved, the page and the recording say that the card is not
   there, and it is looked for again at each start.
5. **A start follows the choice; what runs keeps its own.** The device and
   encoder prepared are replaced only while no pipeline uses them, so an
   output that joins a running one stays on its card. A choice saved while
   nothing runs prepares the card at once, off the interface's thread, so
   that the Output page names the encoder of the next start.
6. **Threads are Automatic, or 1 to the number of processors, 64 at
   most.** rav1e gets a pool of that size and as many tiles, without
   which it would not use them. Microsoft's encoder gets the number up to
   its own limit of 16. A count saved on a larger computer is held to
   this one's.
7. **The cards are listed when the page opens**, on a background thread,
   by asking DXGI. No device is made for the list, and nothing new runs
   at launch while the choice is Automatic.

## Options considered

- **Saving the adapter's LUID**: it is another number after a restart.
- **Two choices, one to compose and one to encode**: each frame would be
  copied between cards through the CPU, which costs what the user wants
  to save.
- **Restarting the outputs when the choice changes**: a stream would be
  cut by a click in Settings.
- **Following a missing card by forgetting it**: an external card is
  unplugged often, and the choice would be made again each time.
- **A free number for the threads**: more threads than processors only
  slows an encoder down.

## Consequences

- `preferences.json` is version 30, with the field `processing`.
- `PreferencesStore` has two methods and `PassedOver` three reasons more,
  all additive.
- The preview and the virtual camera stay on the card of the main
  display. When another card is chosen the picture on the preview and the
  one recorded are composed on two cards.
- A display captured by a card it is not attached to is copied by Windows.
  What this costs was not measured.
- Clips and the emergency slate keep automatic threads. The check of a
  stream profile at the start of the app still describes the encoders of
  the automatic choice.
- More tiles cost a little quality at the same bitrate; 1 thread and
  Automatic give the same stream.

## Verification

- `cargo test -p openrecord-ui --lib -- hotkeys changed_keys processing`:
  keys changed and followed in the rail, on the preview and in the menus;
  the section over fake cards, in both languages.
- `cargo test -p openrecord-desktop --bin openrecord --
  recording::windows::processing_tests`: the app's program over fake cards,
  WARP and Microsoft's encoder: a card saved while a recording runs leaves
  it alone, serves the next one, and one that is gone records with its
  note; the threads saved change what the composed scene's encoder writes.
- `cargo test -p openrecord-gpu --lib -- an_adapter_is_opened_by`: WARP
  opened by its identifier, a missing one said.
- `cargo test -p openrecord-encoding --lib -- thread` and `--test
  mf_video_software -- number_of_threads`: streams of each count decoded
  back.
- `cargo test -p openrecord-storage --lib --test upgrade -- preferences`:
  a version 29 file, written by the build before this one, loads.

Not verified: a run on a computer with two graphics cards, NVENC or a
hardware encoder on a chosen card, an external card unplugged for real, a
display captured from another card, the pages seen in the app's window.
