# ADR-0447: Plugins listed on the site, their files on GitHub

- **Status:** Proposed
- **Date:** 2026-12-30
- **Authors:** BuuDevOff
- **Related:** ADR-0064 (packages, trust, the registry index), ADR-0320
  (browsing a registry in the Marketplace), ADR-0346 (the package as one
  file).
- **Code:** the site's own repository, which is private: the list, the form
  and the review. In this one, only `docs/guide/plugin-sdk.md` so far.
- **Supersedes / superseded by:** none.

## Context

The owner asked for a public registry of plugins, with a listing file and a
way to submit one on the site (2026-12-30), and decided that the files stay
on GitHub. A registry (ADR-0320) serves whole package folders itself and is
signed with a key that nobody holds yet.

## Decision

1. **A listing is a file of its own**, `openrecord-listing.json`, beside the
   `.orplugin` file in a release of the author's repository. The manifest and
   the index keep their formats. `description` is the text for everyone,
   `local_description` the same for a language.
2. **The release proves who submits.** The author gives its address and
   signs in nowhere: only who holds the repository can put the file there.
3. **The site checks before a person does.** It reads the package as
   Open Record does: the exact archive, the signature, every file's hash. It
   copies the pictures and shows no other site's.
4. **A name belongs to the first key and repository accepted** for it. A
   later version needs both, and a higher number.
5. **An owner accepts each version**, with their passkey, and can withdraw
   it. The file on GitHub is read again every day; one that is not the file
   reviewed is withdrawn.
6. **The list grants nothing in the app.** Open Record still installs only
   what a trusted publisher or a trusted registry signed (ADR-0064).

## Consequences

- An author can replace a file on GitHub after the review. For up to a day
  the site then links to a file it has not seen, with the digest of the one
  it has.
- **Needs the owner:** who holds the registry's key. The Marketplace can
  install from the list only once an index is signed with it, and needs a
  way to fetch one file from GitHub, which redirects: point 3 of ADR-0320
  follows no redirect.
