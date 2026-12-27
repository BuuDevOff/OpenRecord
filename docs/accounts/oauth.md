# Platform sign-in with OAuth: what the owner registers

The app signs in with registrations that are **not in the source**. They are
managed in two places:

- **The admin area of the site, Platforms page**: the client identifiers a new
  sign-in uses, and the secrets of Google and Kick. A change there needs no new
  version (ADR-0379).
- **The release workflow**, which gives the compiler the identifiers below
  (ADR-0370). They say which platforms the app offers, and serve Twitch when
  the server does not answer. Without one a platform reads "not set up" and
  takes a pasted stream key.

| GitHub setting | Kind | From |
|---|---|---|
| `OPENRECORD_TWITCH_CLIENT_ID` | Variable | Twitch |
| `OPENRECORD_YOUTUBE_CLIENT_ID` | Variable | Google |
| `OPENRECORD_KICK_CLIENT_ID` | Variable | Kick |

They go in the app's repository, Settings > Secrets and variables >
Actions. The secrets go in the admin area only. Changing an identifier there
signs out the accounts connected with the old one, on YouTube and Kick.

`oauth-providers.json`, in Open Record's per-user configuration directory
(`%LOCALAPPDATA%\OpenRecord` on Windows), adds a platform or replaces one.
Its format is in `crates/storage/src/oauth_providers.rs` and ADR-0189. It
is never committed and is not part of a settings export.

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
three things, which a platform's review of the app may ask about:

- **Adding the channel**, on Twitch, YouTube and Kick: its name, server and
  stream key are read once, on Connect. On YouTube the app creates one
  stream, named Open Record, and Go Live opens a broadcast on it when none
  waits (`crates/streaming/src/provider_metadata/channels.rs`, ADR-0370).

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

Read on 2026-12-27 (<https://dev.twitch.tv/docs/authentication/>). No review.

1. Turn on two-factor authentication on the Twitch account.
2. <https://dev.twitch.tv/console/apps> > **Register Your Application**.
3. Name: `Open Record`, or close to it: it must be unique and may not hold
   "Twitch". OAuth Redirect URL: `http://localhost:47813/oauth/callback`.
   Category: Broadcaster Suite. Client Type: **Public**.
4. Copy the client ID into the admin area and into
   `OPENRECORD_TWITCH_CLIENT_ID`. There is no secret.

Scopes: `channel:read:stream_key`, `channel:manage:broadcast`, `chat:read`,
`chat:edit`. Refresh tokens serve once and last 30 days. Twitch asks for a
check of each sign-in at start and every hour
(`apps/desktop/src/twitch_checks.rs`).

### YouTube (`youtube`)

Read on 2026-12-27
(<https://developers.google.com/identity/protocols/oauth2/native-app>).

1. <https://console.cloud.google.com> > new project > enable **YouTube Data
   API v3**.
2. **Google Auth Platform**: audience External; branding with the site, the
   privacy policy and the terms of openrecord.studio.
3. Data access: add `https://www.googleapis.com/auth/youtube.force-ssl`.
4. Clients > create > **Desktop app**. The client ID goes into the admin area
   and into `OPENRECORD_YOUTUBE_CLIENT_ID`; the secret, shown once, goes into
   the admin area only.
5. Test users first (100 at most, signed out after 7 days), then publish and
   ask for verification: until it is granted, a warning is shown and 100
   users can sign in over the project's life.

The project has 10,000 units of API quota a day, shared by all users.

### Kick (`kick`)

Read on 2026-12-27
(<https://docs.kick.com/getting-started/generating-tokens-oauth2-flow>).

1. Turn on two-factor authentication, then Settings > Developer > create an
   app.
2. Redirect URL: `http://localhost:47813/oauth/callback`. Scopes:
   `channel:read`, `channel:write`, `streamkey:read`, `chat:write`.
3. The client ID goes into the admin area and into
   `OPENRECORD_KICK_CLIENT_ID`; the secret goes into the admin area only.

Kick wants the secret with every token request, so these requests go through
`https://api.openrecord.studio/oauth/kick`, which adds it and keeps nothing.
Google's go through `https://api.openrecord.studio/oauth/youtube` in the same
way.

### TikTok and Instagram

No sign-in is possible: TikTok gives no server or key through a public API,
and Instagram only to a reviewed business app. The Accounts page opens the
page where the platform shows them.

> **Below, everything must be checked against the platform's own
> documentation before it is used**, except the lines marked "read on" a
> date, which come from it.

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

- Reading a stream key on Facebook, X, Dailymotion and Restream: the user
  pastes it.
- No platform has been signed in to; every test runs against in-process
  servers on the loopback interface.
