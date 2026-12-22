# ADR-0207: Localization of the Production views and coverage by default

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 3 (localization, English and French first) and
  11 (GPUI design system and workspace); ADR-0118 (the catalog and the
  language choice), ADR-0158 (coverage, and text made off the draw
  path), ADR-0122 (the recordings library), ADR-0126 (the recovery
  report), ADR-0129 (scene collections), ADR-0162 (the transport bar's
  indicators), ADR-0204 (stem export), ADR-0206 (notifications).
- **Code:** `crates/ui/src/locale/` (`english_recovery.rs`,
  `english_library.rs`, `english_indicators.rs`, `english_scenes.rs`,
  `english_inspector.rs` and their French tables, `MORE_FRAGMENTS`,
  `MORE_SAME_AS_ENGLISH`, `coverage_tests.rs`),
  `crates/ui/src/views/recovery/`,
  `crates/ui/src/views/production/{library,indicators}/`,
  `crates/ui/src/views/production/scenes/{collections,files,device_settings,slideshow_settings,model}.rs`,
  `crates/ui/src/views/production/inspector/model.rs`.

## Context

ADR-0158 moved the Settings pages and the stream's status onto the
catalog, and checked only the files it listed: a view nobody listed
could gain English literals without any test noticing. The views moved
here raised three more questions:

- several areas keep text in state made once and drawn many times: the
  recovery report keeps a refusal, the library keeps its rows and the
  outcome of the last conversion or deletion, the indicators are made
  once per sample, the inspector reads an item into rows when it
  changes;
- some of that text is made on the background executor, where
  `locale::current()` is English whatever the user chose (it is per
  thread);
- the files around the moved ones were being changed by other work at
  the same time, so some functions could not take a new argument
  without editing those files.

## Decision

1. **State keeps what happened, not the sentence.** The recovery model
   keeps the refusal in the port's words and says the sentence around it
   when it is drawn (`refusal(language)`); its rows and notice are made
   for a language (`rows(language)`, `notice(language)`), and a row's
   buttons carry a `Key`. The library keeps the outcome of the last step
   (a conversion, a stem export or a deletion) as an `Outcome` and a
   placeholder as a `Problem` (a key, or a port's sentence), and keeps
   the entries it listed so `speak(language)` remakes the rows when the
   language changes; the view calls it as it draws. A reason a disabled
   button gives is a `Key`.
2. **Text made per sample follows `current()` at the sample.** The
   indicators take the language in their `Reading`; the view's state
   reads `locale::current()` when it applies a sample, so a change of
   language shows at the next one, as the stream's status does
   (ADR-0158).
3. **Text made on the background executor takes the language first.**
   A closure sent to the background executor captures the language read
   on the main thread (`describe_collection(error, language)`,
   `describe_in`, the conversion's notification), never `current()`
   inside it. Work that ends with an outcome rather than a sentence (the
   stem export) returns the outcome, said when it is drawn.
4. **Functions whose callers other work held keep their signature** and
   read `current()` (the scenes rail's captions, questions and menus,
   the inspector's titles and labels): on the main thread it is the
   language the window speaks. Their tests set the language with
   `locale::choose` on a test app and put it back.
5. **Coverage by default.** The check reads every `.rs` file of
   `crates/ui/src` but the catalog itself and the test files. What is
   not moved yet, and what is never drawn (test doubles, the contrast
   and accessibility audits, the headless harness, demo data), is listed
   file by file in `NOT_COVERED` with the reason; an entry that is gone,
   or whose file no longer holds any text that looks like words, fails,
   so the list only shrinks. A literal that looks
   like words but is not shown stays in `ALLOWED` with its reason (key
   names, key contexts, units after a number, product and format names,
   log lines).
6. **Lists of fragments and same-as-English keys per area.** An area's
   English table may list its fragments, and its French table the keys
   it spells as English; `english::MORE_FRAGMENTS` and
   `french::MORE_SAME_AS_ENGLISH` gather them for the catalog's tests,
   so adding an area does not edit those tests again.

## Consequences

- In French now: the recovery notice and report, the recordings
  library, the transport bar's indicators (tooltips, captions, the
  readout's accessible name), the scene collection menu, the scene and
  source file messages, the video device and slideshow settings, the
  scenes rail's captions, removal questions and refusals, the names of
  the kinds of source where the rail's model gives them, and the source
  inspector's filter titles, knob labels, blend modes and accessible
  names.
- Still English, and listed in `NOT_COVERED`: the files other work held
  while this was done (the scenes rail's `mod.rs`, `menus.rs`,
  `scene_list.rs`, `source_settings.rs`, `source_tree.rs`, the
  inspector's `draw.rs` and `mod.rs`, the stage), the transport bar's
  own labels, the workspace menus and buttons, the studio view, the
  hotkey and action names, the Appearance, Destinations, Hotkeys and
  backup panels, the system report, and the audio views another lane
  moves. The inspector's chroma key swatch names are drawn from a
  constant in `draw.rs`.
- Words a port or the domain writes are still shown as they came, in
  English, inside a translated sentence: a recovery reason, a library
  read error, a scene error the rail has no sentence for, durations and
  sizes (`plain_duration`, `plain_bytes`: "2 min 05 s", "412 MB", with a
  decimal point), and the indicators' figures.
- The inspector's rows are said in the language of the moment the item
  was read; a change of language shows when the item changes or is
  selected again. Its knobs' element identifiers are made from their
  label, so they differ by language.
- A new view, or a new file of another lane, fails the check until its
  text is on the catalog or listed with a reason.

## Evidence

- `cargo test -p openrecord-ui locale` (completeness, same-as-English
  and fragment lists, French spacing, the check by default and its
  planted source; a string planted in a new file under `views/` fails
  it).
- `cargo test -p openrecord-ui recovery library indicators scenes
  inspector` (each moved area in English as before, and in French).
- The whole `openrecord-ui` library suite (1211 tests) and
  `cargo clippy -p openrecord-ui --all-targets -- -D warnings` passed on
  a copy of the tree at the commit before the check's change.
- Not verified: no window of the app was opened, so the French text was
  not looked at on screen; its width in the indicators' captions and the
  rail's menus is untested. No native speaker reviewed the French.

## Alternatives considered

- **A `language` argument everywhere.** Cleaner and testable without a
  global, but it would have meant editing files other work held; used
  where the callers were free (recovery, library, indicators).
- **Keep the opt-in list.** A view nobody lists is never checked; the
  task asks that any visible string outside the catalog fails.
- **Translate the domain's names (`SourceKindTag::label`) in the domain.**
  The domain has no notion of a language; the UI maps the tag to a key.
