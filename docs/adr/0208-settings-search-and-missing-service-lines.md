# ADR-0208: Settings search, and a line for a missing service

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 11.7 (Settings categories), 11.10 (keyboard-only
  workflows), 3.5 (localization, keyboard navigation); ADR-0040 (headless
  UI tests), ADR-0118 and ADR-0158 (the catalog), ADR-0157 (high
  contrast), ADR-0160 (the Hotkeys page).
- **Code:** `crates/ui/src/views/settings/search.rs` (the index and the
  matching), `search_bar.rs` (the field, the results, the keys),
  `search_tests.rs`, `service_notice.rs`, `page.rs` (`with_notice`,
  `page_header`), `crates/ui/src/components/find_mark.rs` and
  `panel.rs` (`section_header`), `crates/ui/src/locale/*_search.rs`.
- **Supersedes / superseded by:** none

## Context

Settings has fourteen pages and their sections; finding a setting meant
knowing which page holds it. The pages are drawn by many files, several
of them by other people at the same time, and many are not on the
catalog yet (Appearance is English only). Pages whose service a build
lacks said so in different places: a fact in a list, a note inside a
panel, or nothing at the top.

## Decision

1. **A search field at the top of Settings**, above the category rail.
   Ctrl+F (Command+F on macOS) moves to it from anywhere in the tab.
   While something is typed, its results take the rail's place: each
   result's name and, under it, its page (and section). Up and Down pick
   a result without leaving the field, Enter opens it, a click opens it,
   Escape clears the search. Typing opens nothing.
2. **An index of what the search finds** (`search::ENTRIES`): the
   fourteen pages, their titled sections, and every setting of the
   Appearance page. An entry names its text by the same catalog key or
   constant its page draws, so it cannot drift from the page, and may
   carry keywords from the catalog (`settings.search.words.*`). The
   French keywords list the French names of English-only labels, so a
   French query finds them. Matching folds case and the accents of Latin
   letters; every word of the query must start a word of the entry's
   name (better) or of its name, page, section, page summary and
   keywords (worse), or, at three letters or more, be inside them
   (worst). Ties go to pages, then sections, then settings, then index
   order; at most 12 results.
3. **Opening a result** selects its page. A page opens at its top. A
   section or a setting is marked (a wash and an edge in the palette's
   `selected` and `focus_ring` colours behind its title) and scrolled
   into view through a GPUI `ScrollAnchor` on the page's scroller; a
   setting's control also takes the keyboard focus, which draws the
   focus ring. The mark stays until another page is shown, the tab is
   left or the search is cleared.
4. **Marking without touching every page.** The view hands the text to
   mark to the page build through a thread-local slot that lives only
   for that build (`find_mark::marking`); `section_header` and the
   Appearance page's row labels ask `find_mark::mark` whether their text
   is the one, and the first one is marked. The same shape carries the
   missing-service line to `page_header` (`page::with_notice`).
5. **One line for a missing service**, under the page title, with an
   information mark, announced as a status: the port's own reason where
   it gives one, else a catalog sentence. General and Updates say the
   build never looks for updates (and the panel note that said it is
   gone), Output and Recording give the recorder's reason (Output gives
   Go Live's when only streaming is missing), Recovery the recovery
   report's, Audio the audio engine's; with no services at all every
   page that reads one says so. The facts lists of Output and Recovery
   no longer repeat the line. Accounts and Destinations already said it
   in one line under their title and keep their line; Appearance,
   Video, Virtual camera, Hotkeys, Advanced and Privacy depend on no
   service the in-memory build lacks, or say in their own section what
   a missing probe leaves out.

## Options considered

### Option A — results in a dropdown over the page

- Pros: the rail stays visible.
- Cons: an overlay needs its own focus and dismissal rules and covers
  the page the result opens; the rail is where a page is chosen anyway.

### Option B — results in place of the rail (chosen)

- Pros: one column, no overlay, the field keeps the focus while Up and
  Down move through the results (the combobox pattern).
- Cons: the rail is hidden while a query is typed; Escape brings it back.

### Option C — anchors added to every page by hand

- Pros: no thread-local state.
- Cons: an edit in each page file, several of them shared with other
  work, and a new section would be missed unless its author knew. The
  shared helpers already know the text they draw.

## Consequences

- Every section title drawn by `section_header` can be marked, so a new
  section needs only an index entry; the headless test opens every
  section and setting of the index and fails if its page did not mark
  it and scroll it into view.
- The index lists sections and Appearance settings only; settings of
  other pages are found through their section. A label drawn by another
  helper is not marked until that helper calls `mark`.
- Two sections with the same title on one page: the first is marked.
- The Audio page's routing sections are only drawn once the audio
  routing is read, so in a build without the audio engine the result
  opens the page without a mark.

## Not done

- No check in a real window or with a screen reader: whether Windows
  Narrator reads the results list and the active result as a combobox
  would.
- Settings of pages other than Appearance are not indexed one by one.
- Ctrl+F reaches the field only while the keyboard focus is inside the
  Settings tab (not from the tab bar).
