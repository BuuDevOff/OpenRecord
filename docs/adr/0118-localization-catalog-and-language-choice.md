# ADR-0118: Localization catalog and language choice

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 3 (localization infrastructure, English and
  French first); ADR-0002 (the UI sees ports only), ADR-0040 (headless
  UI tests).
- **Code:** `crates/ui/src/locale/` (`Language`, `LanguageChoice`,
  `Locale`, `Key`, `text`, `fill`, the English and French tables),
  `crates/application/src/ports/system_languages.rs` (`SystemLanguages`,
  `FixedLanguages`), `crates/platform/src/languages.rs`
  (`SystemDisplayLanguages`), `crates/ui/src/views/settings/language.rs`,
  the Recording page (`recording.rs`, `recording_names.rs`,
  `recording_space.rs`), `crates/ui/src/views/settings/language_tests.rs`.

## Context

Every user-facing string was an English literal in the view that draws
it. The interface has to speak English and French first, then more
languages, without:

- allocating text on the draw path: the transport bar promises that
  drawing builds no text, and render-cost tests hold it to that
  (ADR-0040);
- making hundreds of existing tests, which assert English sentences,
  depend on the language of the machine that runs them;
- a new dependency (no crate is downloaded for this).

The language also has to follow the operating system unless the user
picks one, and the UI may not call the operating system itself
(ADR-0002).

## Decision

1. **Keys.** Every translated string has a `Key`, declared once in
   `locale/catalog.rs` with a stable dotted identifier
   (`settings.recording.folder.choose`). The identifier never changes
   once shipped; it is what a translation file or a translator names.
   Renaming the variant does not change it.

2. **Tables.** Each language has its own table, `english.rs` and
   `french.rs`: a list of `(Key, text)` pairs a translator edits without
   touching the views. On first use a table is built into an array
   indexed by key, so a lookup, `text(key, language)`, is an index that
   returns `&'static str` and allocates nothing. A key missing from a
   table falls back to English, and to its identifier if English lacks
   it too.

3. **Slots.** A sentence with a value in it names the value as a slot,
   `{reason}`, filled by `fill(key, language, slots)`. It allocates. The
   Settings pages call it while drawing (a message, the example file
   name, what System gives), as they already built such text; a view
   held to drawing without building text, such as the transport bar,
   makes the sentence once, when its value changes.

4. **Tests.** The catalog's tests check that every key is in every
   table exactly once and nothing else is; that identifiers are unique,
   dotted and lower case; that a translation keeps the English slots and
   closing punctuation, starts with a capital (or a slot) and differs
   from the English; and that French puts a no-break space, never a
   plain one, before `:`, `;`, `?` and `!` (except in the sentence that
   lists the characters a file name cannot hold, which names them as
   themselves), and uses typographic apostrophes. Where English text must match an application or domain
   `Display` (folder problems, file name pattern errors), a test compares
   them, so the two cannot drift.

5. **Which language.** `Locale`, a GPUI global, holds the user's
   `LanguageChoice` (System or a fixed language) and what the system
   said (`SystemLanguage`: a supported language, only unsupported ones,
   or nothing read). The language in use is the fixed choice, else the
   first of the system's preferred display languages the interface has,
   else English. A tag is read by its language subtag, BCP 47 (`fr-CA`)
   or POSIX (`fr_FR.UTF-8`), in any case; `C` and `POSIX` name none.
   Without the global, as in most headless tests, the interface speaks
   English.

6. **The system's languages** come through a new port,
   `SystemLanguages`, and a new field of `UiServices`,
   `system_languages` (`FixedLanguages::none()` by default). The shell
   reads it once, as the window opens. `SystemDisplayLanguages` in the
   platform crate implements it: `GetUserPreferredUILanguages` on
   Windows, declared in its own FFI module rather than through the
   `windows` crate's `Win32_Globalization` feature, which would rebuild
   that crate for one function; elsewhere `LANGUAGE`, then the first of
   `LC_ALL`, `LC_MESSAGES` and `LANG`, as gettext reads them.

7. **The choice** is made in Settings, in the Language section at the
   top of the General page: System, English, Français. System is translated; each language keeps its own
   name, as language menus do. The section says what System gives on
   this computer, what is translated so far, and that the choice resets
   when Open Record closes. Changing it sets the global and redraws every
   window at once.

8. **Views keep what happened, not sentences.** A message such as
   "Could not save that folder: {reason}." is kept as the event and its
   values, and said in the language of the frame that draws it, so a
   change of language needs no new message. A text field keeps its
   accessible name; the section that owns it renames it when it draws in
   another language.

9. **Scope of the first area.** Settings > Recording (the folder, File
   names and Disk space sections, the page's facts) and the Language
   section are on the catalog and translated into French. Every other
   string, the Settings rail included, is still an English literal and
   is moved area by area.

## Consequences

- A French user sees the Recording page and the Language section in
  French, the rest in English, and is told so in the Language section.
- The choice is held in memory. The preferences port
  (`PreferencesStore`, `AppearancePreferences`) is used by the UI and
  frozen for this work, so no field was added to it. **Proposal:** a
  `language: Option<String>` (a key such as `fr`, `None` for System) in
  the saved preferences, read before the window opens, with the same
  delayed save as the appearance.
- The composition root (`apps/desktop/src/main.rs`,
  `with_system_languages`) gives the UI `SystemDisplayLanguages`, so
  System follows the languages the operating system prefers. Until that
  was wired the app gave `FixedLanguages::none()`, System read as "could
  not read" and the interface started in English; `UiServices::in_memory`
  still gives it, for tests.
- Reasons the adapters write themselves (`RecordingsFolderError::NotSaved`,
  a preferences save error) are shown as they came, in English, inside a
  translated sentence. Making them translatable means giving those
  errors closed variants.
- Text in a slot is not checked for grammar: French sentences are
  written so a slot stands alone (after a colon), never inside an
  agreement.
- The tables live in Rust, compiled in. Moving them to files read at
  start (Fluent, gettext) stays possible: the stable identifiers are the
  file keys, and `text` would read the loaded table instead.

## Evidence

- `cargo test -p openrecord-ui locale` (catalog completeness, slots,
  punctuation, French spacing, fallback, tag parsing, resolution order,
  the global's lifecycle).
- `cargo test -p openrecord-ui settings::language` and
  `settings::recording` (the section's labels and lines; the Recording
  page's sentences in both languages; folder problems and pattern errors
  equal to their `Display` in English).
- `settings::language_tests` (headless, ADR-0040): the Recording page is
  drawn in English, switched to French and back without closing, and its
  fields' accessible names follow at the next frame; a French system
  opens it in French; the Language section is driven with Right, Home
  and Down alone and the language follows each key.
- `cargo test -p openrecord-platform languages`: the gettext order, `C`
  and `POSIX`, the split of the Windows list, and a live call on this
  Windows 11 machine that returns at least one language name.
- `cargo test -p openrecord-desktop --bin openrecord
  the_interface_follows_the_languages_the_system_prefers`: the services
  the composition root builds answer the system's languages, where the
  in-memory services answer none.
- Not verified: the app's window was not opened, the platform adapter
  was compiled and run on Windows only, and the macOS system language
  list is not read.

## Alternatives considered

- **`sys-locale` in the UI crate.** It is already in the lock file
  (through `cosmic-text`), but it would be a new direct dependency of
  the UI, and the UI calling the operating system breaks ADR-0002.
- **Fluent or gettext files.** Plural rules and runtime loading are not
  needed by the strings moved so far, and both need new dependencies.
  The identifiers keep that door open.
- **One macro holding both languages per key.** It makes a missing
  translation a compile error, but puts every language in one file a
  translator cannot own; separate tables with a completeness test were
  preferred.
- **Reading the system language in each test run.** Rejected: on a
  French machine every English assertion would fail.
