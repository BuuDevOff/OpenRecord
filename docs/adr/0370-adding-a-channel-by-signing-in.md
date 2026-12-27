# ADR-0370: Adding a channel by signing in

- **Status:** Proposed
- **Date:** 2026-12-27
- **Authors:** BuuDevOff
- **Related:** ADR-0189 (OAuth with PKCE), ADR-0253 (the Accounts page),
  ADR-0190, ADR-0341 and ADR-0348 (titles), ADR-0305 (chat).
- **Code:** `apps/desktop/src/sign_in_apps.rs`, `twitch_checks.rs`;
  `crates/application/src/services/oauth/accounts.rs`,
  `ports/destinations/channels.rs`;
  `crates/streaming/src/provider_metadata/channels.rs`;
  `crates/ui/src/views/settings/account_channels.rs`.
- **Supersedes / superseded by:** the part of ADR-0189 and ADR-0253 that
  says the build ships no registration. The rest of them stands.

## Context

Until now each user had to register an application of their own with a
platform, write it in a file, add a destination by hand and paste its key.
The owner asked for a sign-in that works out of the box, with as much as
possible on the user's computer and nothing about users kept on a server.

What the platforms allow, read in their documentation on 2026-12-27:

| Platform | Sign-in from a desktop app | Key through the API |
|---|---|---|
| Twitch | PKCE, no secret, exact redirect address | Yes |
| YouTube | PKCE, any loopback port; the "secret" of a desktop client is not one, but may not be published in source code | Yes, and a broadcast must be opened |
| Kick | PKCE **and** a client secret | Yes |
| TikTok | No API gives a server or key | No |
| Instagram | Only through a reviewed business app, no desktop flow | No |

## Decision

1. **The build carries Open Record's registrations**, given to the compiler
   by the release workflow and never written in the source. A build without
   one says the platform is not set up. `oauth-providers.json` still adds or
   replaces one.
2. **Connect on a platform's row adds the channel**: sign in, read the name,
   server and key of the account, save them as a destination with its account
   connected. A channel already there gets its key brought up to date. If a
   step fails nothing is kept and the access is revoked.
3. **YouTube gets a stream of its own**, named Open Record, reused every
   time. Go Live opens a broadcast on it when none waits, because a key alone
   shows nothing on YouTube. If that fails, the stream still starts and the
   user is told.
4. **Everything stays on the computer** for Twitch and YouTube: the app talks
   to them directly.
5. **Kick goes through a relay** on `api.openrecord.studio`, since its secret
   cannot be in the app. The relay adds the secret and passes the answer on.
   It stores and logs neither code, token, account nor address, and serves
   this app only. The key is read by the app from Kick directly.
6. **TikTok and Instagram have no sign-in.** Their rows open the platform's
   own page where the key is, and the form to paste it in. Reading the key
   out of another program is not acceptable.
7. **Twitch sign-ins are checked** at start and every hour, as Twitch
   requires, with Twitch only and only when one is connected.

## Consequences

- The owner registers the app once per platform; until then nothing changes
  for users.
- Until Google verifies the app, YouTube shows a warning and accepts 100
  users. All users share one daily API quota.
- Kick sign-in stops working when the relay is down; a channel already added
  keeps streaming with its key.
- Tests play the platforms in memory. No real account has been signed in.
