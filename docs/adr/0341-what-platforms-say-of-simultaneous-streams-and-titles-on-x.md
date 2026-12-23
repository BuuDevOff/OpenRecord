# ADR-0341: What the platforms say of simultaneous streams, as information, and titles on X

- **Status:** accepted (2026-12-23, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` section 9 ("Implement provider
  metadata/title/category where official APIs permit; respect platform
  terms and simultaneous-stream restrictions"); ADR-0190 (stream titles
  and terms, whose decision 5 this changes), ADR-0014 (the platform
  catalog), ADR-0189 and ADR-0253 (sign-in), ADR-0247 (background
  notices).
- **Code:** `crates/domain/src/stream/simultaneous.rs` (`DOCUMENTED`,
  `terms`, `notes`); `crates/application/src/services/destinations/metadata.rs`
  (`METADATA_APIS`, `UNUSED_METADATA_APIS`);
  `crates/streaming/src/provider_metadata/x.rs`;
  `crates/ui/src/views/settings/destinations/stream_metadata.rs`;
  `crates/ui/src/views/production/channels.rs` (`terms_lines`).
- **Supersedes / superseded by:** changes decision 5 of ADR-0190.

## Context

ADR-0190 wrote two tables without reading a page: what each platform's
terms say about streaming elsewhere at the same time (empty), and which
official API sets a title (written from memory). Its Go Live refused a
start when a platform's terms forbade company, a rule that never applied
because the table was empty.

The platforms' own pages were read on 2026-12-22. Two things came out of
it that the shape of ADR-0190 did not hold:

- Most rules are conditions, not a yes or a no: Twitch asks for the same
  quality and for no other platform's chat on the stream; Kick pays its
  partners less. The one platform found to forbid it, Douyu, forbids it
  without its written consent. Open Record can see none of that.
- X has a public API that sets the title and the live category of a
  broadcast.

## Decision

### 1. Four answers, each with its pages

`SimultaneousStreams` is `Allowed`, `Conditions`, `Forbidden` or
`NotDocumented`. An entry of `DOCUMENTED` holds the rule, a sentence in
Open Record's words, and the pages read with the date each shows. An entry
may be `NotDocumented`: it then says what was read and what it does not
say. A platform with no entry is `NotDocumented` too. Only pages of the
platform itself count; a search result or an article never does.

| Platform | Rule | First page (date it shows) |
| --- | --- | --- |
| Twitch | conditions | Terms of Service, section 11 (2026-08-12) |
| YouTube | allowed | Help, "Stream across platforms" (none) |
| Kick | conditions, for the Partner Program | Help, multistreaming (none) |
| TikTok | not found for an ordinary LIVE; forbidden during a Shop LIVE in Thailand | LIVE Studio guidelines (none); TikTok Shop Thailand (2026-09-22) |
| Instagram | allowed | Live Producer (2022-11-02) |
| Facebook | not found | Live rules, help (none), developer policies (2026-12-01) |
| X | allowed | Help, Live Studio (none) |
| LinkedIn | allowed | Help, broadcaster features (none) |
| Steam | allowed | Steamworks broadcast FAQ (none) |
| Vimeo | allowed | Help, simulcasting (2026-11-03) |
| Dailymotion | allowed | Help, simulcasting (none) |
| Mixcloud | not found | Blog (2024-10-29), help (none) |
| Telegram | not found | Terms, group calls (none) |
| Huya | not found | Streamer agreement (2026-11-11) |
| Douyu | forbidden without written consent | Streaming agreement, article 1.5 (2020-08-06) |
| Weibo | not found | Service agreement (none), live API (2024-07-03) |
| niconico | allowed | N Air announcement (2025-06-25) |
| Odnoklassniki | allowed | Blog (2018-11-12) |
| Restream | not found | Terms of Service (2020-11-25) |
| Amazon IVS, IVS Real-Time | not found | AWS service terms, section 58 (none) |
| Cloudflare Stream | allowed | Simulcasting (2026-04-21) |
| Owncast | allowed, the server is the user's | Broadcasting guide (none) |

### 2. Information, never a refusal

Go Live no longer refuses a start for a platform's terms.
`LiveService::with_simultaneous_policy` and `StreamAlone` are gone. The
terms bind the user, who may hold an agreement or a consent Open Record
does not know of, and a page read once may be out of date. The user is
told in two places:

- **Settings > Destinations**, in the Title section: the rule, the
  sentence, then the page and the day it was read.
- **Channels**, before Go Live: with channels of at least two platforms on
  and no stream running, a note under the rows names the platforms that
  forbid it, set conditions, or have no known rule, and says that this
  stops nothing.

The start logs the platforms concerned by identifier.

### 3. The title APIs, checked

The requests of Twitch, Kick and YouTube match their references. What the
reading changed:

- YouTube takes 100 characters and refuses `<` and `>`; the form and the
  adapter check both. Its API host is `youtube.googleapis.com`.
- An entry of `METADATA_APIS` carries its permission (scope), what the
  platform checks first, the limits of a title and the page's date.

| Platform | Request | Permission | Review, as far as the pages say |
| --- | --- | --- | --- |
| Twitch | `PATCH /helix/channels` | `channel:manage:broadcast` | none named |
| YouTube | `PUT /youtube/v3/videos?part=snippet` | `youtube.force-ssl` or `youtube` | Google verifies a public app |
| Kick | `PATCH /public/v1/channels` | `channel:write` | none named |
| X | `PUT /2/broadcasts/:id` | `broadcast.read broadcast.write` | an X developer app; an account allowed to go live |

### 4. Titles on X

On X a title belongs to a broadcast. The adapter lists the user's
broadcasts and changes the one that is `RUNNING`, or else the one not
started yet. With none, or several alike, it changes nothing and answers
`MetadataError::NoBroadcast`. YouTube follows the same rule: the live
broadcast, or else the only one waiting, never one of several. The
adapter creates no broadcast: going live on X publishes a post. A category
is a word of X's list (`gaming`), so `MetadataApi::category` says whether
a platform takes a number or a word.

### 5. Official APIs Open Record does not use

`UNUSED_METADATA_APIS` lists Facebook, LinkedIn, Dailymotion, Telegram,
Weibo, Odnoklassniki, Restream and Owncast, with the reason: a review of
each app, a title given only when an event is created, a key or a sign-in
Open Record does not have. The form says that it cannot use that API,
rather than that none exists. For the other platforms, no page read names
an API that sets the title of a live stream.

### 6. A title that was not set says why

The notice of a title not set (ADR-0247) says what to do for each kind of
failure: connect the account, no single broadcast open, refused, or the
platform did not answer. The hook of `MetadataPublisher::when_failed` gets
the first error.

## Options considered

- **Keep the refusal for a platform that forbids it.** Rejected: it would
  stop a user who has Douyu's consent, or an old page's rule.
- **Ask for a second press of Go Live**, as the upload check does.
  Rejected: it is a block, and the note is there before the first press.
- **Say nothing for a platform that allows it.** Rejected in Settings,
  where the page is worth showing; kept in Channels.

## Consequences

- A rule is as old as its page and the day it was read; both are shown.
  Reading them again is a task for each release.
- The titles still need the owner to register the app with each platform
  (`docs/accounts/oauth.md`), and were tried against a server on this
  computer only.
- X's list of broadcasts is read one page of 100 long.
- A title is set before the stream starts: on X, with no broadcast open
  yet, it is not set, and the notice says so.

## Compliance and license notes

No new dependency. No text of a platform is copied: the rules are in Open
Record's words.
