# ADR-0366: Settings: one row, fewer words

- **Status:** Proposed
- **Date:** 2026-12-25
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 11.7; ADR-0208 (settings search), ADR-0161
  (motion).
- **Code:** `crates/ui/src/views/settings/page.rs`,
  `crates/ui/src/views/settings/rail.rs`,
  `crates/ui/src/views/settings/category.rs`.
- **Supersedes / superseded by:** the "In this build" and "Coming later"
  lists that ADR-0292 keeps true are gone from the pages.

## Context

The pages explained themselves at length: lists of facts about the build,
what is planned, and two or three sentences under a switch. The owner found
them useless and asked for a new design with smooth motion.

## Decision

- A setting is one row: its name, at most a short line, and its control on
  the right. Rows are parted by a hairline. All pages use the same row.
- The lists of facts are removed. A limit that changes what the user gets
  stays where it applies, as one line: a canvas the encoder cannot draw, an
  input nobody hears, a preference that will not be saved. The Output page
  keeps what this computer uses, after its settings. The Privacy page keeps
  its two lists, which are its content.
- Warnings about privacy, encryption and lost frames stay beside their
  control. How things work goes to the user guide.
- The rail has an icon per page and four groups. Its selection glides to
  the page picked, and the page comes in from the side of the rail it is
  on. Each plays once, nothing moves at rest, and reduced motion lands at
  once.
- The Updates page is one panel: the version, where the check stands and
  one button.

## Consequences

- The order of the pages in the rail changes. Page and focus names do not.
- The keys of text fields, sliders and the mixer are listed in the user
  guide only.

## Alternatives considered

- **Fold the explanations behind an (i) button:** still text nobody asked
  for, with one more control per row.
