# ADR-0450: Settings for each source of a plugin, and the viewers of the streams

- **Status:** Proposed. The owner asked for the viewer counter, each platform
  on its own and the user's logo (2026-12-30).
- **Date:** 2026-12-30
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 12.9h; ADR-0064 (capabilities), ADR-0305 (accounts of
  the chats), ADR-0306 (pictures of a plugin), ADR-0449 (host API 0.1.3).
- **Code:** `crates/domain/src/plugin/settings.rs`;
  `crates/application/src/ports/{plugin_pictures,viewers}.rs`,
  `services/viewer_watch.rs`; `crates/plugins/src/media/pictures.rs`,
  `protocol/settings.rs`, `runtime/views.rs`;
  `crates/updates/src/viewer_counts.rs`;
  `crates/ui/src/views/production/scenes/plugin_settings.rs`;
  `apps/desktop/src/viewer_counts.rs`.
- **Tests:** `crates/plugins/src/media/tests.rs`,
  `crates/updates/src/viewer_counts_tests.rs`,
  `crates/application/src/services/viewer_watch_tests.rs`,
  `crates/ui/src/views/production/scenes/plugin_settings_tests.rs`; the
  reference plugin's own repository runs it in this host.
- **Supersedes / superseded by:** adds to ADR-0306, under which every source of
  a plugin showed the same picture.

## Context

A plugin drew one picture, the same in every source that showed it, and the
user could set nothing. A viewer counter needs both: Twitch here, YouTube
there, each with a logo. It also needs a number that no plugin can ask for
without the user's accounts, which a plugin must never hold.

## Decision

1. **A plugin offers settings, each source keeps its values.** `offer-settings`
   lists up to 16: a choice, a toggle or a picture, each with a label by
   language, English at least. The menu of the source shows them. The values
   are in the scene file, version 20.
2. **One picture for each set of values.** `picture-settings` tells the values
   under a number, `draw-frame` names it, and `end-picture` says that no source
   has asked for it in 10 seconds. Two sources with the same values share one.
   Open Record keeps 256 MiB of drawn pictures for a plugin at most, the ones
   asked for the longest ago going first, and takes an offer a second.
3. **The user's picture is copied** into the plugin's data folder, 16 MiB at
   most, under the hash of its content: the plugin learns no path. It is copied
   on a thread of its own: a file changed in place is seen again at the next
   launch. One that cannot be copied is tried again every 5 seconds, and a copy
   that went is made again. A file that is not a picture, not there or too large
   is refused when it is chosen, and the menu says why one kept from before is
   not shown.
4. **`read-viewers`, a permission of low risk**, for programs only, in manifest
   format 4. `viewers` tells the state of each platform the user has a channel
   on (`live` with a number, `offline`, `unknown`), when it changes. No token,
   channel name or address reaches the plugin.
5. **Open Record asks the platforms**, with the account linked to the channel
   and no scope it did not have: Twitch and Kick every 30 seconds, YouTube every
   90. Only while a plugin with the permission runs and Open Record streams. The
   channels of one platform are added up, and so are the streams of one YouTube
   channel. A number stays for 3 minutes when its platform does not answer.
6. **No number is made up.** The other platforms are `unknown`.

## What YouTube costs

YouTube gives the app 10,000 units a day, shared by all its users
(`docs/accounts/oauth.md`), the chats and the titles included. The streams on
air are named by `liveBroadcasts`, asked until two answers in a row are the
same, then only once one of them is over; `videos` gives the viewers of all of
them in one question. That is 40 questions an hour for a channel, so 40 units
if each costs one, which was not checked in Google's console: the whole
allowance would be 250 hours of streaming a day with a counter, all users
together. A stream of the same channel that starts more than 90 seconds after
the first is not counted until one of them ends.

## What the platforms give

Read on 2026-12-30:

| Platform | Number | Read from |
|---|---|---|
| Twitch | yes, no scope | [Get Streams](https://dev.twitch.tv/docs/api/reference#get-streams) |
| YouTube | yes, unless the channel hides it | [Videos](https://developers.google.com/youtube/v3/docs/videos) |
| Kick | yes, `channel:read` | [Channels](https://docs.kick.com/apis/channels) |
| Instagram | documented, but Open Record has no Instagram account to ask as | [Live API](https://developers.facebook.com/documentation/instagram-platform/live-api/reference) |
| TikTok | none found in the public documentation | [Scopes](https://developers.tiktok.com/doc/tiktok-api-scopes) |
| Facebook | not known: the reference page could not be read | |

## Options considered

- **Settings of the plugin as a whole.** Then one counter for every source.
- **One plugin per platform.** Six permissions prompts for one widget.
- **Settings in the manifest.** They could be shown while the plugin is off,
  but each change would be a manifest format, and nothing is drawn then anyway.
- **Giving the plugin the user's token.** Never.

## Consequences

- An older build sets a version 20 scene file aside.
- A setting has no free text and no colour yet.
- **Not verified:** the numbers of a real stream. The answers of the platforms
  are played by a server in the tests.
