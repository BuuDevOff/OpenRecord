# ADR-0379: The app's registrations come from its server

- **Status:** Proposed
- **Date:** 2026-12-27
- **Authors:** BuuDevOff
- **Related:** ADR-0189 (OAuth with PKCE), ADR-0370 (adding a channel by
  signing in).
- **Code:** `apps/desktop/src/sign_in_apps.rs`, `accounts.rs`;
  `crates/updates/src/oauth/registered.rs`;
  `crates/application/src/services/oauth.rs`, `oauth/accounts.rs`,
  `ports/oauth.rs`, `ports/destinations.rs` (`CredentialKind::OAuthClientId`).
- **Supersedes / superseded by:** decisions 1 and 4 of ADR-0370, for where a
  registration comes from and for YouTube. The rest of it stands.

## Context

A build carries its client identifiers, and carried Google's client secret. To
change one, or to replace a secret, a new version had to be published and
installed by everyone. The owner asked to manage each platform's keys from the
admin area, Google's included.

## Decision

1. **At each new sign-in the app reads `https://api.openrecord.studio/oauth/apps`**,
   a public list of client identifiers. It is read on Connect only, never at
   start, and is not kept. The request carries nothing about the user.
2. **The identifiers of the build stay.** They say which platforms the Accounts
   page offers, without asking the network, and serve Twitch when the server
   does not answer.
3. **YouTube's token requests go through the relay, as Kick's do.** The secret
   leaves the program. Revoking stays between the app and Google, which asks for
   no secret there. Without the server, no new YouTube or Kick sign-in starts,
   and the user is told before a browser opens.
4. **A sign-in keeps the identifier it was made with**, stored beside its refresh
   token and removed with it: a token serves that identifier only. When the
   relay no longer knows it, the user is asked to sign in again.
5. **`oauth-providers.json` wins.** A platform the user registered themselves
   never uses the server's identifier or the relay.
6. **A renewal that is refused is not repeated for a minute** on its own: the chat
   asks for a token often, and the relay counts requests per address.

## Consequences

- The project's server now sees YouTube tokens as they pass. It keeps none,
  which the app cannot check: the privacy page and the threat model say so.
- When that server is down, YouTube and Kick sessions cannot be renewed: a
  YouTube access token lasts about an hour. The stream key keeps working.
- Someone who takes over the server could give another identifier: the platform's
  page would then name another app. The addresses the browser and the app talk to
  are in the program and cannot be changed that way.

## Alternatives considered

- **Keep Google's secret in the build:** it cannot be changed without a release.
- **Read the list at start:** a request for everyone, for a sign-in few make.
- **Take the endpoints from the server too:** it could then send users to any page.
