# ADR-0320: Browsing the plugin registry in the Marketplace

- **Status:** accepted (2026-12-23, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 11.9 and 12.4; ADR-0064 (packages, trust, the
  registry index), ADR-0233 (the index's format and the host's refresh and
  fetch), ADR-0290 (the review before an install, which this reuses),
  ADR-0036 (the HTTPS client).
- **Code:** `crates/application/src/ports/plugin_registry.rs`
  (`PluginRegistryPort`, `RegistryShelf`),
  `crates/application/src/services/plugin_shelf.rs` (search, category,
  what is installed), `crates/plugins/src/registry.rs` (`IndexListing`)
  and `registry/web.rs` (`WebRegistry`),
  `crates/plugins/src/host/marketplace.rs` (`HostRegistry`),
  `crates/updates/src/folder.rs` (`HttpsFolder`),
  `apps/desktop/src/plugins.rs`,
  `crates/ui/src/views/marketplace/browse.rs`.
- **Supersedes / superseded by:** none. Point 7 of ADR-0290 holds only
  while the trust file names no registry.

## Context

The host verifies a signed registry index, remembers its sequence, turns
off what it withdraws and fetches a package it lists (ADR-0233). Nothing
in the app called any of it: the build had no network source, the index
named plugins by identifier only, and the Marketplace tab said browsing
was not there. Open Record has no registry of its own and no key for one;
a user or a team can run one, by naming it in `plugin-trust.json`.

## Decision

1. **The index may say what a plugin is.** Each plugin takes four optional
   fields: `name`, `publisher`, `summary` and `category` (`source`,
   `audio-effect`, `widget`, `destination`, `theme`). They are held to 80,
   80 and 300 characters without control characters; a category this build
   does not know counts as none. They are signed with the index and only
   shown: permissions, publisher and version are read again from the
   package's manifest before an install. The format stays 1, since no
   registry has been published in it.
2. **A port to browse with.** `PluginRegistryPort` gives the last index
   accepted from memory, refreshes it, and downloads one version into a
   folder. The newest version not withdrawn is the one offered. An expired
   index can still be read; nothing is downloaded from it.
3. **Read file by file over HTTPS.** `WebRegistry` reads the layout of a
   mirror folder (`index.json`, `index.sig`,
   `packages/<id>/<version>/...`) through whatever reads its files; in the
   app, `HttpsFolder` under the address of the trust file. No redirect is
   followed, no cookie, token or version is sent, and no answer is read
   past the size the format or the package's manifest gives.
4. **Nothing connects by itself.** The launch, and opening the tab, read
   memory only. The list is read when the user presses Read the list or
   Refresh the list, and a package when they press Install or Update.
5. **An install goes through the same question.** The downloaded folder is
   handed to Settings > Plugins, which checks it, shows the publisher, the
   signature and every permission, and installs it once allowed, as one
   picked from the disk (ADR-0290). The registry adds no second way in.
   The folder stays in the host's staging until the next download or the
   next start.

## Consequences

- With a registry named in the trust file, the Marketplace searches it,
  filters it by category, installs and updates from it. Uninstalling,
  going back and permissions stay on the Plugins page the tab leads to.
- Without one, the tab says so, as before.
- **Needs the owner:** whether Open Record runs a registry, who holds its
  key, and what it admits. Nothing here ships an address or a key.
- Not verified: a real registry over the Internet, and the tab on screen.
  The tests use a mirror folder, a plain HTTP server on the loopback
  interface and headless windows.

## Options considered

- **Ship the client with an address of our own.** There is no such
  service; a dead address would make every tab open on an error.
- **Install straight from the list.** Fewer steps, but the permissions the
  list could show are the registry's word; the manifest checked on this
  computer is what is granted.
- **Read the list when the tab opens.** The registry would learn each time
  a user looks at the tab, which they did not ask for.
