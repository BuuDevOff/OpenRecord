# ADR-0373: First steps in the app

- **Status:** Proposed
- **Date:** 2026-12-27
- **Authors:** BuuDevOff
- **Related:** ADR-0265 (safe mode and the first start), ADR-0370 (adding a
  channel by signing in), ADR-0371 (the installer).
- **Code:** `crates/ui/src/views/welcome.rs`,
  `crates/ui/src/components/mini_studio.rs`,
  `crates/application/src/ports/welcome.rs`,
  `crates/storage/src/welcome.rs`.
- **Supersedes / superseded by:** nothing.

## Context

The owner asked for a more complete setup: the theme, signing in and a
tutorial that can be skipped. The installer has no preferences, no store for
keys and no sign-in, an update shows only its progress, and the portable
copies never run it.

## Decision

1. **The first steps are in the app**, in place of its tabs, and the
   installer ends by opening it. Its last page says what comes next.
2. **Theme, tour, channels**, in that order. The tour is four pages. The
   channels come last, as pasting a key goes on in Settings.
3. **Everything can be passed**: a page, the tour, or all of it with Skip or
   Escape.
4. **They show once on a computer**, after an update to the version that
   brings them too. A small file says they were seen; it is written when they
   end, not when they open. A safe start does not show them.
   Settings > General shows them again.
5. **They keep nothing of their own.** The theme is the shell's setting, and
   the rows of the channels are those of the Accounts page. Where this build
   signs in nowhere, the page offers the stream key instead.
6. **The question about reports and statistics comes before them**, on a page
   of its own that is not passed (ADR-0377).

## Consequences

- The preview does not run while they are open.
- The studio they show is a drawing. It has to be kept like the real one
  when the panels move.

## Verification

- Headless tests: the pages, the theme, passing them, a safe start, and that
  each page fits the smallest window in English and French.
- The `pictures` workflow photographs each page in both languages.
