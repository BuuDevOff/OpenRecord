# ADR-0158: Localization coverage and text made off the draw path

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 3 (localization, English and French first);
  ADR-0118 (the catalog and the language choice), ADR-0040 (headless UI
  tests), ADR-0072 (Go Live and the stream's status).
- **Code:** `crates/ui/src/locale/` (the per-area tables
  `english_settings.rs`, `french_settings.rs`, `english_production.rs`,
  `french_production.rs`, `current`, `coverage_tests.rs`), the Settings
  pages, `crates/ui/src/views/update.rs`,
  `crates/ui/src/views/production/{stream_status,stream_health,live,channels}.rs`.

## Context

ADR-0118 put the Recording page and the Language section on the catalog
and left every other string an English literal, to be moved area by
area. Moving the rest of Settings and the stream's status raised four
questions the first area did not:

- one table per language grows to several hundred entries edited by
  several people at once;
- some words are the same in French (Audio, Destinations, a product
  name with its version) and some keys are clauses joined into a
  sentence by the code (a failure's reason after a colon, a note after
  a semicolon), which the catalog's tests refused;
- nothing stops a view that is "on the catalog" from gaining a new
  English literal later;
- the stream's summary beside Go Live, the channels' rows and the time
  on air are made when a sample changes them, in code that holds no
  `App`, and the production view's sampling loop lives in a file this
  work could not change at the time.

## Decision

1. **Tables per area.** Each language has one table per area: the first
   ones (`english.rs`, `french.rs`), the other Settings pages
   (`*_settings.rs`) and the Production tab (`*_production.rs`). A
   language lists its tables in `TABLES`; the catalog builds them into
   one array as before, so a lookup is still an index. Keys stay in the
   one `keys!` list of `catalog.rs`, so identifiers stay unique.

2. **Same as English, and fragments, are listed.** The French table
   names the keys it spells as English (`SAME_AS_ENGLISH`); the test
   asserts that the keys whose texts are equal are exactly those, so a
   forgotten translation still fails and the list cannot rot. Clauses
   joined into a sentence are listed in the catalog's tests
   (`FRAGMENTS`) and must start with a small letter in every language;
   every other key starts with a capital or a slot. Joiners that differ
   between languages (`{first}; {second}`, which French writes with a
   no-break space) are keys too. Plurals are two keys (`_one`,
   `_many`) chosen by the code; numbers with a decimal are a key with
   slots (`{whole}.{tenth} Mbps`, `{whole},{tenth} Mbit/s`).

3. **The coverage check.** `locale/coverage_tests.rs` reads the sources
   of the views on the catalog (files, or folders walked so a new file
   is covered) and fails on any string literal, outside comments and
   inline test modules, that looks like words a person reads: it starts
   with a capital, or, with its `{…}` slots left out, holds a letter and
   a space. A type name such as `UpdatesPage` (a `Debug` output) passes.
   An allowlist names a literal that is not shown, with its file and
   the reason; an entry that no longer matches fails. A planted source
   tests the scan itself (comments, raw strings, continuations,
   character literals, out-of-line test modules, slot-led text).

4. **Text made off the draw path follows `locale::current()`.** The
   language [`init`] and [`choose`] last set is also kept per thread,
   read by `locale::current()`. The stream's status keeps the language
   it was said in; every sample goes through
   `ProductionView::show_destinations`, which compares it with
   `current()` and says the summary, the channels' rows and the time on
   air again when it changed, from the last statuses it kept. A change
   of language therefore shows at the next sample (about a second while
   the stream runs); nothing is built while drawing. The functions that
   make the text take the language as an argument, so they are tested
   in both languages without any global.

## Consequences

- The Settings rail and the General, Accounts, Output, Recording,
  Recovery, Video, Audio, Virtual camera, Advanced, Privacy and Updates
  pages, the update notice, the stream's status (the summary beside Go
  Live, its accessible name, the time on air, and the status words of a
  channel's row), and the Go Live and Record controls (labels, accessible
  names, and what the status line says over them) speak French. The
  Language section says which parts are. The Go Live and Record
  controls follow `current()` at each sample, as the stream's status
  does.
- Still English, and not covered by the check: the Appearance,
  Destinations and Hotkeys pages; panels other work added to translated
  pages while this was done (the backup panel on Advanced, the routing
  view on Audio); the names of the canvas shapes on the Video page (the
  domain's `AspectPreset` names, such as Square); the rest of the
  Channels panel; the Replay, Screenshot and Virtual camera controls,
  the readout, chat and library hints, and the transport bar's own
  labels (`controls.rs` in part, `transport.rs`, `capture.rs`), which
  other work was changing at the same time. Sentences a port gives (the
  recorder's setup line, a reason a stream cannot start) stay in the
  port's words.
- `current()` is state beside the `Locale` global. A test thread starts
  in English, whatever another test chose (libtest runs each test on its
  own thread); a test that sets the `Locale` global directly does not
  move `current()`. Text made with an `App` at hand reads
  `locale::language(cx)` instead.
- The scan cannot tell a single small word (`"frame"`) from an
  identifier, and reads only the covered files: text a covered view
  draws from an uncovered module is not checked. Each such module is
  moved and covered on its own (the update view was, for the Updates
  page's status line).
- Reasons that ports and adapters write themselves (a recorder's setup,
  a routing issue, a save error) are still shown as they came, in
  English, inside a translated sentence, as ADR-0118 says. The stream's
  failure reasons are not: `StreamFailure` is closed, so each has a key,
  and a test holds the English key equal to `StreamFailure::message`.
- The app still starts in English until the composition root passes the
  system's languages (ADR-0118's proposal, still open): one field in the
  `UiServices` that `apps/desktop/src/main.rs` builds.

## Evidence

- `cargo test -p openrecord-ui locale` (completeness, same-as-English,
  fragments, French spacing, `current()` per thread, the coverage check
  and its planted source).
- `cargo test -p openrecord-ui settings::` (each moved page's text in
  both languages where it is built from state; every Settings page drawn
  headless with a French system, which shows the pages draw, not what
  text is on them).
- `cargo test -p openrecord-ui stream_status stream_health live channels
  update` (the summary, the rows, the health note, the time on air and
  the update notice in both languages; a change of language while on air
  says them again).
- Not verified: no window of the app was opened; the French text was
  not looked at on screen, so its width in the narrowest rail and bar is
  untested beyond the short reasons' 24-character budget.

## Alternatives considered

- **A `language` argument on `show_destinations` and the sampling
  loop.** Cleaner, but the loop is in `views/production/mod.rs`, which
  other work held; `current()` needs no change there.
- **Observing the `Locale` global in the production view.** Same file;
  and it would still need the last statuses to say the summary again.
- **A lint or a macro instead of the source scan.** A custom lint needs
  a toolchain component; a macro cannot see literals passed to GPUI
  builders. The scan is plain Rust in a test.
