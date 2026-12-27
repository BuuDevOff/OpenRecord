# ADR-0380: An alpha or a beta opens only while it may send its reports

- **Status:** Proposed
- **Date:** 2026-12-27
- **Authors:** BuuDevOff
- **Related:** ADR-0377 (telemetry only after a yes), ADR-0364 (clips kept
  ready), ADR-0371 (the installer), ADR-0373 (the first steps).
- **Code:** `crates/ui/src/views/settings/telemetry_consent.rs`
  (`access_closed`), `crates/ui/src/views/welcome.rs`,
  `apps/desktop/src/lifecycle.rs` (`needs_telemetry`),
  `crates/application/src/services/clip_keeper.rs`.
- **Supersedes / superseded by:** amends points 3, 6 and 7 of ADR-0377 for
  versions before a stable one. The rest of it stands: nothing is measured or
  sent before a yes, in any version.

## Context

ADR-0377 lets a person refuse and use the app all the same. The owner wants
test versions to be used by people who send what they are tested for: who
allows it has the app, who does not has not.

## Decision

1. **A version with a pre-release part needs the three**: crash and error
   reports, performance statistics, usage statistics. While one is off, a page
   in place of the tabs says so. It has the same Yes as the question, a button
   that quits and a link to the site.
2. **The sending is never forced.** Nothing is sent while the app is closed.
3. **It is said before the answer**, on the question, in the setup's terms and
   on Settings > Privacy.
4. **Read from the answers each time**, not kept apart: no page, safe start or
   save that failed goes past it.
5. **Nothing runs behind it.** The background shortcuts, the projectors and
   the panels in their own windows do nothing, and no clip is kept.
6. **A recording or a stream is never cut.** Turning a switch off stops the
   sending at once; the page comes when the output ends.
7. **Stable versions keep the choice of ADR-0377.** A debug build, which sends
   nothing, asks for nothing.

## Consequences

- Whoever refuses keeps their recordings and settings, and can uninstall or
  wait for a stable version.
- **Legal risk, open.** Under the GDPR a consent that access depends on may not
  count as freely given (article 7(4)). No lawyer
  has looked at it yet. The site's privacy page must say the same as the app
  as soon as a version is published.
- The Privacy page no longer lists what the app sends and keeps: its three
  switches say what each sends, and a button opens the site. The full list
  stays in `docs/security/privacy.md`.

## Alternatives considered

- **Always on, without asking (ADR-0375):** refused by the owner.
- **Closing at once during a recording:** the person could no longer stop it.

## Verification

- Headless tests: the page stays after a no, after Enter, Escape and what opens
  another page, and on a safe start; one switch turned off brings it, and not
  in a stable version; it waits for the end of a recording; it fits the
  smallest window in English and French.
- A test of the clips: none is kept while the app is closed.
