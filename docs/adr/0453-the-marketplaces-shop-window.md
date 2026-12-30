# ADR-0453: The Marketplace's shop window

- **Status:** Proposed.
- **Date:** 2026-12-30
- **Authors:** BuuDevOff
- **Related:** ADR-0320 (browsing the registry), ADR-0422 (one folder for
  plugins), ADR-0447 (plugins listed on the site), ADR-0448 (the signed list).
- **Code:** `crates/application/src/ports/plugin_showcase.rs`;
  `crates/ui/src/views/marketplace/`;
  `crates/updates/src/showcase.rs`; `apps/desktop/src/plugins.rs`.
- **Tests:** `crates/updates/src/showcase_tests.rs`, `fuzz_tests.rs`;
  `crates/ui/src/views/shell/registry_tests.rs`;
  `apps/desktop/src/plugins_install_tests.rs`.
- **Supersedes / superseded by:** adds to ADR-0320 and ADR-0448.

## Context

The signed list has what is needed to install a plugin: its name, its summary,
its permissions, the address of its file and its hash. The site's page shows
more: a logo, a banner, pictures of the plugin in use, a longer text, how often
it was downloaded, and what is new or trending. The Marketplace had none of it.

## Decision

1. **It is read from the site's API**, `https://openrecord.studio/api`:
   `plugins/window`, then `plugins/picture/<number>/<name>` for each picture that is
   not on the disk yet. `<name>` is `logo`, `banner` or `image-1` to `image-5`.
   A reference of any other form is refused, so the answer cannot send the app
   elsewhere. No redirect is followed. The long texts come in
   the first answer; the list of the site's own page leaves them out.
2. **It is not signed, and decides nothing.** Which plugins exist, their names,
   versions, permissions and files come from the signed list alone. What the
   shop window says of a plugin that list does not hold is not shown.
3. **It is read only at the press that reads the list** in the Marketplace.
   Nothing connects at the start, when the tab opens, or to show a picture.
4. **It is kept on the disk**, in `plugins/marketplace-showcase/`: the answer as
   checked, in `showcase.json`, and the pictures. Each file is written beside
   its place and renamed over it. A file that cannot be read counts as none. A
   picture nothing names any more is removed at the next refresh. When the site
   cannot be reached, or its answer cannot be read, the one before stays.
5. **Everything is bounded**, from the network and from the disk alike:

   | What | At most |
   |---|---|
   | The answer | 1 MiB, 200 plugins |
   | The long text of a plugin, in each language | 8,000 characters, no control character but the new line, none that turns the text around |
   | Pictures of a plugin | a logo, a banner and 5 others |
   | A picture | 2 MiB; its first bytes say PNG, JPEG or WebP |
   | All the pictures on the disk | 64 MiB, the logos first, then the banners |
   | Time | 20 seconds a file; no other picture is asked for after 60 seconds |

   A field that is not as expected counts as missing, a plugin without a good
   identifier is left out, and the rest of the answer is kept. A picture that
   cannot be read is left out until the next refresh.
6. **Only Open Record's registry has one.** For a registry the user named in
   `plugin-trust.json`, the site is asked nothing.

7. **The page is made of what is read.** With eight plugins or more, a row for
   those trending, new and updated, and one for each category, when it has at
   least three; with fewer, one list. A row the site has nothing for is not
   there. A plugin without a picture gets a cover drawn from its category.
8. **It costs nothing at rest.** Pictures are cut to the size they are drawn at,
   off the interface thread, 48 at most, and given back when the page changes or
   the tab is left. What moves answers the pointer or an arrow, then stops; with
   reduced motion it does not move.

`showcase.json` has a version. It is a copy of what the site says, so another
version is not migrated: it counts as none, and the next refresh replaces it.

## Why not in the signed list

- Every version already installed reads that list, and refuses all of it for
  one text that is too long. It is the worst place to add texts and addresses.
- What is signed is what a person accepted. The figures and the trends change
  every day without a decision.
- The pictures would make each reading of the list much larger, also for
  **Check for updates**, which shows none.

## What the site sees

Ordinary requests, as for the list: the IP address, the path and the user agent
`OpenRecord`. No cookie, token or version, and nothing about the plugins
installed. All the pictures that are missing are asked for at once, whatever the
user looks at, so the requests do not say which plugin interests them.

## Consequences

- Whoever controls the site, without the key of the list, could show false
  pictures, texts and figures beside a plugin that was really accepted. They
  could not add a plugin, change its name or its permissions, or change what is
  downloaded.
- A picture is decoded by the app. Its first bytes are checked here; its
  dimensions have to be bounded where it is decoded.
- The texts are long and unsigned: they are shown as plain text, never as links.
