# ADR-0378: Updates from the releases page when GitHub's API asks to wait

- **Status:** Proposed
- **Date:** 2026-12-27
- **Authors:** BuuDevOff
- **Related:** ADR-0036 (the update check), whose request stays the first one.
- **Code:** `crates/updates/src/github.rs`.

## Context

GitHub answers 60 API requests an hour without an account, counted for a whole
internet connection. Open Record asks once per start, but other programs, or
other people at a school, an office or behind a VPN, share the count. The owner
met it on 2026-12-27: "http status: 403", and no way to look for an update.

## Decision

1. The API is asked first, as before. Only a 403 or a 429 leads to the page;
   any other error is said as before.
2. The versions then come from the feed of the releases page,
   `github.com/BuuDevOff/OpenRecord/releases.atom`. Only its `<id>` elements are
   read: release notes are escaped there and cannot add a version.
3. The feed names no files. For the three newest versions they are read from
   `SHA256SUMS.txt` of the release. A release without it, or an older one, is
   offered by its page only.
4. The same client is used: HTTPS only, no token, cookie, version or identifier.
   The installer is still checked against the checksums of its release.

## Consequences

- Up to four more requests to github.com, only when the API refuses.
- The feed holds the ten newest releases, enough to find a newer one.
- Its format is not a promise of GitHub. If it changes, no version is found
  there until the API answers again.
