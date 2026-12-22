# ADR-0189: OAuth sign-in with PKCE and a loopback redirect

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 9.3 ("Implement OAuth/PKCE where supported,
  manual stream keys, secure credential storage, token refresh/revocation
  and redacted logs"), ADR-0014 (credential store, `OAuthRefreshToken`),
  ADR-0023 and ADR-0036 (rustls with *ring* and the platform verifier).
  Code in `crates/application/src/ports/oauth.rs`,
  `crates/application/src/services/oauth.rs` (`OAuthService`),
  `crates/updates/src/oauth/` (`HttpOAuthTransport`,
  `LoopbackRedirectListener`, `RingOAuthEntropy`, and the tests' fake
  authorization server), `crates/storage/src/oauth_providers.rs`
  (`oauth-providers.json`). Owner checklist in `docs/accounts/oauth.md`.
- **Supersedes / superseded by:** none

## Context

Six catalog platforms accept an OAuth sign-in as well as a stream key
(Twitch, YouTube, Facebook, X, Dailymotion, Restream; ADR-0014). The
credential store already has a kind for an OAuth refresh token, and
`DestinationService::remove` already deletes it, but nothing obtained,
refreshed or revoked a token. The rules for this round: no new
dependency of any kind, no client identifier or secret in the
repository, nothing ever contacting a real platform, and tokens absent
from every log and error.

## Decision

1. **Provider-neutral flow.** Authorization code grant for a native app
   (RFC 8252) with PKCE `S256` only (RFC 7636); `plain` is never sent.
   Verifier and state are 32 bytes each from the system's random source,
   base64url without padding (43 characters).
2. **Two steps.** `OAuthService::begin` validates the configuration,
   binds the listener and returns a `PendingAuthorization` whose URL the
   UI opens in the browser (GPUI's `open_url`); the service never starts
   a browser. `OAuthService::complete` waits for the callback, exchanges
   the code with the verifier and stores the refresh token.
3. **Loopback listener.** Binds `127.0.0.1` only, on a port the system
   picks unless the configuration fixes one; the redirect URI names
   `127.0.0.1` or, when configured, `localhost`. It polls a non-blocking
   socket with a deadline and a cancellation token, reads at most 8 KiB
   of request head with a 5 s read timeout, answers other paths 404 and
   other methods 405 and keeps waiting. The first callback ends the
   wait: its `state` is compared in constant time before anything else
   is trusted; a parameter sent twice, a missing state or another state
   is `StateMismatch`; an `error` parameter is `AuthorizationRefused`
   with only a known RFC 6749 code kept. The browser gets a fixed page
   that reflects nothing, with `no-store`, `no-referrer` and a
   `default-src 'none'` content policy.
4. **Transport.** ureq on rustls with the *ring* provider and the
   operating system's trust store, HTTPS only, **no redirects followed**
   (a code or token is only ever sent to the configured endpoint), 30 s
   in all, answers up to 64 KiB. Error statuses are read as answers so
   that `invalid_grant` can be told from a transient failure; only the
   `error` code is read, never `error_description`. `expires_in` is read
   as a number or a numeric string, `scope` as a string or an array.
   Token type other than bearer is refused. Client secrets are sent with
   `client_secret_post`.
5. **Storage and refresh.** The refresh token goes into the existing
   `CredentialStore` under `CredentialKind::OAuthRefreshToken` (no new
   kind: the port item is used by the UI and by the storage naming). The
   access token stays in memory. A token is refreshed when less than
   `min(5 min, lifetime / 2)` remains. One lock covers every refresh and
   unlink, so a rotating refresh token is never used twice; a rotated
   token replaces the stored one, and a refresh that returns none keeps
   the old one. `invalid_grant` on refresh forgets the stored token and
   answers `RelinkRequired`; any other failure keeps it, and the cached
   access token serves until it actually expires. The one lock is shared
   by every destination, so a slow refresh (30 s at most) delays the
   others; the service is called off the UI thread. If a new refresh
   token cannot be stored after a sign-in, the tokens are revoked, best
   effort, and the sign-in fails.
6. **Unlink.** Revoke the refresh token, then the access token (RFC
   7009), when a revocation endpoint is configured; then delete the
   stored token **whatever the platform answered**. The outcome says
   whether the platform confirmed (`Revoked`, `NotSupported`,
   `NothingToRevoke`, `Failed`), so the UI can send the user to the
   platform's own page when needed.
7. **Redaction.** Codes, verifiers, states, tokens, the authorization
   URL and the client secret are `Secret`s (redacted `Debug`, zeroed on
   drop on a best-effort basis). Every `OAuthError` variant prints a
   fixed sentence; store errors become a fixed `Storage`. The service's
   `tracing` events carry the destination number and the error's
   sentence only.
8. **Configuration.** The owner fills `oauth-providers.json` (format
   `openrecord.oauth-providers`, version 1) in the per-user config
   directory: per catalog platform that accepts OAuth, the endpoints,
   client identifier, optional client secret, scopes, extra
   authorization parameters and redirect shape. Unknown fields are
   refused; endpoints must be HTTPS (plain HTTP only to a loopback host,
   for test servers, and the production transport refuses it anyway).
   The file is read only, is not in the settings archive, and its errors
   name the platform and the rule, never a value.
9. **Placement.** The adapters live in `openrecord-updates`, the only
   adapter crate that already has ureq, *ring* and serde_json: a new
   crate or another crate would need new manifest lines. They share no
   state with the update check. Moving them to an accounts crate is a
   later, mechanical change.

## Options considered

### Option A: the above (loopback redirect, PKCE, adapters in `openrecord-updates`)

- Pros: what RFC 8252 recommends for desktop apps; no new dependency;
  provider-neutral; every step testable against a local server.
- Cons: the crate name no longer describes all it holds.

### Option B: device authorization grant (RFC 8628)

- Pros: no listener.
- Cons: not offered by every platform here, and the user types a code;
  kept as a possible later addition per platform.

### Option C: an embedded web view for the sign-in

- Rejected: RFC 8252 section 8.12 says native apps must not use embedded
  user agents for authorization requests; it would also add a dependency.

### Option D: a custom URI scheme redirect

- Rejected for now: it needs a registry entry on Windows (no registry
  writes in this round) and any app can claim a scheme.

## Consequences

- A destination can be linked, refreshed and unlinked once the owner has
  filled `oauth-providers.json` and the UI calls the service. The
  composition root wiring and a Settings control are not written yet.
- `DestinationService::remove` deletes the stored refresh token without
  revoking it; revoking first needs `OAuthService::unlink` called before
  the removal, or the destination service taking the OAuth service.
- `DestinationService` still refuses platforms that only accept OAuth
  (none in the catalog today).
- Reading an ingest URL or a stream key with the access token is per
  platform and not written.
- `client_secret_basic` is not implemented.
- ureq builds the form body in its own `String`, which is not zeroed.
  ureq logs (through `log`, at `debug`) the method, URL and headers of
  each request and the response's head, never a body; tokens travel in
  bodies only, since the client secret is sent with `client_secret_post`
  and no `Authorization` header is set.
- Every test runs against an in-process authorization server on the
  loopback interface; no platform has been signed in to, and the
  platform notes in `docs/accounts/oauth.md` are to be checked against
  each platform's developer documentation.

## Compliance and license notes

No new dependency. ureq (MIT OR Apache-2.0), rustls (Apache-2.0 OR ISC OR
MIT), *ring* (Apache-2.0 AND ISC) and serde_json (MIT OR Apache-2.0) were
already in the build through ADR-0036.

## References

- RFC 6749, The OAuth 2.0 Authorization Framework.
- RFC 7636, Proof Key for Code Exchange (appendix B test vector used in
  the tests).
- RFC 8252, OAuth 2.0 for Native Apps (sections 7.3, 8.3, 8.5, 8.12).
- RFC 7009, OAuth 2.0 Token Revocation.
- RFC 4648, base64url (section 10 test vectors used in the tests).
