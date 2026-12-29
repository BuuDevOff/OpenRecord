# ADR-0422: Everything of plugins in one folder

- **Status:** Accepted (owner, 2026-12-29)
- **Date:** 2026-12-29
- **Authors:** BuuDevOff
- **Related:** ADR-0320 (the marketplace), `docs/dev/plugins.md`,
  `docs/security/privacy.md`.
- **Code:** `crates/plugins/src/host/layout.rs`,
  `apps/desktop/src/plugins.rs`, the Plugins page.

## Context

The trust list was in the settings folder and the rest in its `data` folder,
under four names. The owner asked for one plugins folder with the installed
plugins, the marketplace and the trust list.

## Decision

One folder, `plugins`, in the settings folder:

| Path | What it holds |
| --- | --- |
| `plugin-trust.json` | The publishers and the registry the user trusts |
| `plugins.json` | The plugins installed, and what each may do |
| `installed/<id>/<version>` | Their files |
| `data/<id>` | What each keeps for itself |
| `marketplace/` | The last registry list accepted, and its signature |
| `staging/` | Copies shown and not installed yet |

- **Open plugins folder**, on the Plugins page, opens it.
- It is not in the Videos folder, beside the recordings. A plugin runs with
  fewer rights than Open Record and Windows refuses it a write there; and a
  folder people share or copy to another disk is no place for programs and for
  the keys that say which of them may run.
- At the first start, what the old places hold is moved by renaming. What is
  already in the new place is never replaced, and a move that fails leaves the
  file where it was, with a line in the log.

## Consequences

An older Open Record does not find plugins installed or moved by this one.
