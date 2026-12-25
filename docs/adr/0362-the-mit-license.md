# ADR-0362: The MIT license

- **Status:** Accepted
- **Date:** 2026-12-25
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 1.5a; `LICENSE`, `NOTICE`, `CONTRIBUTING.md`;
  `docs/licensing/`.
- **Supersedes / superseded by:** replaces the Open Record License 1.0 of
  2026-12-24.

## Context

The Open Record License 1.0 was the MIT text plus a ban on resale. The
[Open Source Definition](https://opensource.org/osd) does not allow such a
ban, so the project could not be called open source. The owner wants it to
be, and wants everyone to keep the copyright in their own code.

## Decision

Open Record is under the unmodified MIT license. The owner chose it on
2026-12-25 over the AGPL and over keeping the ban, knowing that anyone may
then sell Open Record or use it in a closed product.

- Everyone who wrote a part owns that part and licenses it under the same
  terms. There is no agreement to sign.
- The copyright line names BuuDevOff and the Open Record contributors.
- GPL code is still not copied in: a program that contains it must be
  distributed under the GPL as a whole. `deny.toml` keeps its list.

## Consequences

- Copies of `0.1.0-alpha.1` were received under the Open Record License
  1.0. The repository's code is offered under the MIT license from now on.
- The license is permanent for the copies already given: a later version
  can have other terms, the ones published cannot be taken back.
- The license covers the code, not the name or the logo; there is no
  policy for them yet.
