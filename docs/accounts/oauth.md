# Platform sign-in with OAuth: what the owner registers

Open Record ships with **no client identifier and no client secret**.
Before a platform can offer "Sign in" instead of a pasted stream key, the
owner registers the app with that platform and writes its registration
into `oauth-providers.json` in Open Record's per-user configuration
directory (`%LOCALAPPDATA%\OpenRecord` on Windows; see
`crates/storage/src/paths.rs`). The format is described in
`crates/storage/src/oauth_providers.rs` and in ADR-0189. This file is
never committed and is not part of a settings export.

> **Everything platform-specific below must be checked against each
> platform's own developer documentation before it is used**, except the
> lines marked "read on 2026-12-22", which come from it (ADR-0341). The
> rest lists what to look for, and the values named are starting points to
> verify, not facts.

## What the app does, on every platform

- Authorization code grant with PKCE `S256` (RFC 6749, RFC 7636), for a
  native app (RFC 8252).
- Redirect URI on the loopback interface:
  `http://127.0.0.1:<port>/oauth/callback` by default, with a port the
  system picks. A platform that compares the full redirect URI, port
  included, needs a fixed `"port"` in the file; one that only accepts
  the name `localhost` needs `"host": "localhost"`. The listener always
  binds `127.0.0.1`.
- The refresh token is kept in the OS credential store (Windows
  Credential Manager, macOS Keychain, Secret Service), under the
  destination, as `oauth-refresh-token` (ADR-0014). The access token is
  kept in memory only, and refreshed before it expires.
- Unlink revokes the tokens at the platform's revocation endpoint (RFC
  7009) when one is configured, then forgets them in any case.
- A client secret, when the platform requires one, is sent in the body of
  token and revocation requests (`client_secret_post`). HTTP Basic
  client authentication (`client_secret_basic`) is not implemented yet.
  A desktop app cannot keep a secret confidential (RFC 8252 section 8.5).

## What the access token is used for

Beyond the token and revocation endpoints, a linked account is used for
two things, which a platform's review of the app may ask about:

- **The stream's title and category**, on Twitch, YouTube, Kick and X:
  set once the stream runs, with what the user wrote for that
  destination. The app first asks Twitch who is signed in, YouTube and X
  for the user's broadcasts, to find the one on air or about to start,
  and YouTube for that video's other details, which it sends back
  unchanged (`crates/streaming/src/provider_metadata/`,
  ADR-0190, ADR-0341, ADR-0348).
- **The chat**, once the user opens it: read and written on YouTube;
  written on Kick, whose chat the app cannot read; written on Twitch,
  which can be read without an account (`crates/updates/src/chat_api/`,
  `crates/streaming/src/chat/twitch.rs`, ADR-0305).

## What to register and find out, per platform

For each platform, write down from its developer documentation:

1. Where the app is registered, and which client type fits a desktop
   app (public / native / installed / desktop).
2. The redirect URI rules: is `http://127.0.0.1` accepted, with any port
   or only a registered one? Is `localhost` required?
3. Whether PKCE `S256` is supported, and whether a client secret is still
   required with it.
4. The authorization, token and revocation endpoints.
5. The scopes needed to read the ingest server and stream key, or to
   create a broadcast, and any review the platform requires for them.
6. Whether refresh tokens are issued, how long they last, whether they
   rotate, and any extra authorization parameter needed to get one.
7. The platform's terms for third-party broadcasting software.

### Twitch (`twitch`)

- To check: app registration in the Twitch developer console; whether a
  "public" client can use the authorization code flow with PKCE without a
  secret; whether the redirect URI must match exactly, port included.
- Starting points to verify: endpoints under `https://id.twitch.tv/oauth2/`
  (`authorize`, `token`, `revoke`); a scope that reads the stream key;
  `chat:read` and `chat:edit` to write in the chat (ADR-0305).
- Read on 2026-12-22: the title and category need
  `channel:manage:broadcast`; the authorization code flow with PKCE is
  meant for desktop apps that cannot keep a secret
  (<https://dev.twitch.tv/docs/authentication/getting-tokens-oauth/>).

### YouTube (`youtube`)

- To check: a Google Cloud project with an OAuth consent screen and a
  "Desktop app" client; whether loopback redirects accept any port; that
  the desktop client's secret is sent in token requests; the verification
  Google requires for YouTube scopes.
- Starting points to verify: Google's authorization endpoint
  (`https://accounts.google.com/o/oauth2/v2/auth`), token endpoint
  (`https://oauth2.googleapis.com/token`) and revocation endpoint
  (`https://oauth2.googleapis.com/revoke`); an extra parameter
  `access_type=offline` to receive a refresh token.

- For the chat (ADR-0305): the scope
  `https://www.googleapis.com/auth/youtube.force-ssl` to read and write
  it, or `youtube.readonly` to read it only.
- Read on 2026-12-22: the title and category need `youtube` or
  `youtube.force-ssl`, and Google verifies a public app that asks for a
  user's data.

### Kick (`kick`)

- For the chat only: Kick streams with a key. To check: app registration
  in Kick's developer settings; that its OAuth 2.1 flow takes PKCE and a
  loopback redirect for a desktop app, and whether a client secret is
  required.
- Starting points to verify: endpoints under `https://id.kick.com/oauth/`
  (`authorize`, `token`, `revoke`); the scopes `channel:read` and
  `chat:write`.
- Read on 2026-12-22 (<https://docs.kick.com/getting-started/generating-tokens-oauth2-flow>
  and its changelog of 2026-12-17): the title and category need
  `channel:write`; PKCE is required **and** a client secret; the redirect
  URI must match a registered one exactly, so set a fixed `"port"`, and
  Kick recommends `localhost`; revocation takes the client credentials by
  HTTP Basic only, which Open Record does not send, so Unlink forgets the
  tokens here and Kick does not confirm it.

### Facebook (`facebook`)

- To check: whether Meta's login supports PKCE and a loopback redirect
  for a desktop app at all, or only another flow; the Live Video API
  permissions and their app review; how long tokens last and whether a
  refresh token exists.

### X (`x`)

- To check: whether X's OAuth 2.0 authorization code flow with PKCE
  accepts a loopback redirect, the client type for a native app, the
  scopes for live broadcasting through its media studio API, and whether
  that API is available to the owner's account tier.
- Read on 2026-12-22 (<https://docs.x.com/livestream-api/authentication>):
  the Livestream API takes OAuth 2.0 with PKCE; the title and live category
  need `broadcast.read` and `broadcast.write`, and `offline.access` gives a
  refresh token.

### Dailymotion (`dailymotion`)

- To check: the partner API's OAuth support for desktop apps, PKCE and
  loopback redirects, and the scope for creating live streams.

### Restream (`restream`)

- To check: the Restream developer portal's OAuth application, whether it
  requires a client secret, its redirect URI rules, and the scope that
  reads the stream key.

## Not covered

- Reading an ingest URL or a stream key with the access token is per
  platform and not written yet: the user pastes the key.
- No platform has been signed in to; every test runs against in-process
  servers on the loopback interface.
