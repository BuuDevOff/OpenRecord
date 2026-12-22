# ADR-0253: Platform accounts on the Accounts page

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 9.3e, ADR-0189 (OAuth sign-in with PKCE and a
  loopback redirect), ADR-0014 (credential store), ADR-0159 (settings
  backup, whose section this round also put on Settings > Advanced).
  Code in `crates/application/src/services/oauth/accounts.rs`
  (`AccountLinks`), `crates/ui/src/views/settings/account_links.rs` and
  `accounts.rs`, `apps/desktop/src/accounts.rs`.
- **Supersedes / superseded by:** none

## Context

ADR-0189 built `OAuthService` and its adapters but left the composition
root wiring and a Settings control unwritten, so the shipped app could not
link an account. The service links a *destination* (`DestinationId`),
while Settings > Accounts lists *platforms*. The program ships no client
identifier: a platform offers a sign-in only once the owner has filled
`oauth-providers.json`. The views may only see application types.

## Decision

1. **One application holder, `AccountLinks`.** It keeps the
   `OAuthService` and the configuration of each platform the provider file
   names, and offers `offers(platform)`, `begin(destination)`,
   `complete(pending, platform, cancel)`, `is_linked`, `unlink` and
   `refresh` by destination. A platform without a configuration is refused
   with `OAuthError::InvalidConfiguration` (no new error variant). Its
   `Debug` names the platforms only, never a configuration. `refresh`
   forgets the cached access token and asks for a new one with the stored
   refresh token, so the user can check that the platform still honours
   the link; `invalid_grant` gives `RelinkRequired` as in ADR-0189.
2. **`UiServices::accounts: Option<Arc<AccountLinks>>`.** `None` in the
   in-memory services and whenever the destination list is not the saved
   one: the page then says sign-in is not available, as before.
3. **Composition root.** In `with_persistent_destinations`, once the saved
   list and the system credential store are wired, `accounts::with_accounts`
   reads `oauth-providers.json` from the same folder and builds the service
   over that same credential store, so the refresh token sits beside the
   stream keys and `DestinationService::remove` deletes it. A provider file
   that cannot be used offers no platform and is logged by its rule only.
   The HTTPS transport is built on its first use (`OnDemandTransport`), and
   the loopback listener opens only when the user clicks Connect: wiring
   reaches no platform, listener or credential store, which a composition
   test checks with counting fakes.
4. **The page, by destination.** Each catalog platform with a sign-in keeps
   its row. When the build offers a sign-in on it, the destinations saved
   on that platform get a line under the row: whether an account is
   connected (with the scope granted, when known in this session) and
   Connect, Cancel, Refresh or Disconnect. A platform with a sign-in but no
   destination says to add one; "Use a stream key" stays. A platform the
   file does not name keeps a disabled Connect saying the sign-in is not set
   up; without `AccountLinks` it says sign-in is not available yet.
5. **The browser only on a click.** Connect calls `begin` on the click,
   then `cx.open_url` with the authorization URL, then waits for the
   browser on the background executor with a cancellation token. The URL
   is never drawn or logged. Cancel, leaving the page or hiding the
   Settings tab drops the canceller, which ends the wait with `Cancelled`.
   Reading what is linked happens once per showing of the page, on the
   background executor; drawing the page opens nothing.
6. **Words.** Every new line is a catalog key with its French text. The
   error sentence of `OAuthError` follows a colon and stays in English, as
   other ports' errors do.

## Options considered

### Option A: lines per destination under each platform (chosen)

- Pros: matches the service's key; no identifier is invented; the user
  sees which channel each account belongs to.
- Cons: a platform with no destination cannot be connected until one is
  added.

### Option B: one account per platform

- Rejected: the service and the credential store key tokens by
  destination; a per-platform account would need a new key kind, a change
  to a frozen port item the UI already uses.

### Option C: a Connect step inside the Destinations form

- Not done now: it would change the destination form, another lane's
  file. It can call the same `AccountLinks` later.

## Consequences

- The shipped app links, refreshes and unlinks accounts for the platforms
  the owner set up, through the browser and the loopback listener.
- "Show the account" means connected or not, and the scope granted during
  this session: nothing reads the account's name from a platform yet
  (ADR-0189 leaves the per-platform APIs unwritten).
- `DestinationService::remove` still deletes the refresh token without
  revoking it first (ADR-0189).
- Tested over fakes and the real loopback listener with a fake transport;
  no real platform, browser or system credential store was reached. The
  owner's check of a real sign-in follows `docs/accounts/oauth.md`.

## Compliance and license notes

No new dependency.
