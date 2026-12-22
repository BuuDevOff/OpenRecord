# ADR-0036: Update check against the GitHub releases

- **Status:** accepted (2026-12-22, by the owner)
- **Date:** 2026-12-13
- **Authors:** BuuDevOff
- **Related:** `TASK.md` section 11 (the Updates category of Settings),
  section 13 (threat model of updates) and section 14 (signing, upgrade
  tests); ADR-0035 (releases, installers and `SHA256SUMS.txt`); ADR-0014
  (per-user config directory).
- **Supersedes / superseded by:** none

## Context

The owner asked for automatic updates that check the GitHub releases.
ADR-0035 publishes each release on GitHub with a Windows installer, a
macOS disk image, a Linux AppImage, portable archives and
`SHA256SUMS.txt`. Every `0.x` release is published as a GitHub
pre-release.

Constraints that shaped the choice:

- Until now Open Record opened no network connection of its own, and the
  Privacy page said so. A check must carry nothing that identifies the
  user and must be possible to turn off.
- Nothing is signed: there is no code-signing certificate and no signing
  key for the releases.
- The Windows installer installs for the current user without
  administrator rights (ADR-0035) and can run silently.
- The macOS app is not notarized and the AppImage is one file the user
  placed somewhere: replacing either from inside the app needs more than
  is in place.
- A recording must never be cut short by an update.

## Options considered

1. **A third-party updater (Sparkle, WinSparkle, Velopack, the
   `self_update` crate).** Each brings its own feed format, signing scheme
   or packaging, and most cover one platform. Their value is the
   signature check, which needs a signing key the project does not have.
   Rejected for now.
2. **`/releases/latest` of the GitHub API.** One request, but it leaves
   out pre-releases, so it would never see a `0.x` release. Rejected.
3. **List the releases with the GitHub API and pick by SemVer
   (chosen).** One unauthenticated `GET` lists up to 100 releases; the app
   chooses with its own version rules, whatever GitHub's pre-release flag
   says. On Windows the installer of the chosen release is downloaded,
   checked against the release's checksums and started; elsewhere the
   release page opens.

## Decision

- **Versions.** `openrecord_domain::version::Version` parses SemVer 2.0
  strictly (no `v`, no leading zeros, no build metadata) and orders by
  SemVer precedence. `offered_update` offers the newest published version
  above the running one. A version with a pre-release part
  (`1.0.0-rc.1`) is offered only to a build that has one too; a stable
  build is offered stable versions only. GitHub's pre-release flag is
  ignored, since ADR-0035 sets it on every `0.x` release.
- **When.** A debug build and the `0.0.0` placeholder never check, so no
  development run and no build before the first release opens a
  connection. A release build checks once per start, off the UI thread,
  unless the user turned it off. Settings > Updates also has Check now.
- **The request.** `crates/updates` (adapter) sends
  `GET https://api.github.com/repos/BuuDevOff/OpenRecord/releases?per_page=100`
  with `Accept: application/vnd.github+json`, the API version header and
  the fixed user agent `OpenRecord-update-check`. It sends no token, no
  cookie, no version and no identifier. Drafts and tags that are not
  `v<SemVer>` are skipped. Responses are capped at 8 MiB.
- **HTTP and TLS.** `ureq` 3 (MIT or Apache-2.0), with rustls, ring and
  the operating system's certificate verifier already used by
  `crates/streaming`. Only HTTPS is accepted, with at most 5 redirects;
  GitHub's download links redirect to its asset host.
- **Installing on Windows x64.** When the release has
  `OpenRecord-<version>-windows-x64-setup.exe` and `SHA256SUMS.txt`, the
  notice offers Update. The checksums are read first; the installer is
  streamed into `%TEMP%\OpenRecord-update\<name>.part` (at most 1 GiB)
  while its SHA-256 is computed, removed if it does not match, renamed
  otherwise. The installers and partial downloads of earlier updates are
  removed first; an installer already there, kept when a recording held
  the update back, is hashed again and used while it matches. It is
  started with
  `/SILENT /SUPPRESSMSGBOXES /NORESTART /RELAUNCH=1`. Open Record then
  quits. The installer closes what is left of it, installs, and, given
  `/RELAUNCH=1`, opens it again as the user who started the installer
  (a `[Run]` entry with `runasoriginaluser`, not a post-install
  checkbox).
- **Elsewhere.** On macOS, on Linux and for a release without the
  installer or the checksums, the button reads Download and opens the
  release page.
- **Recordings.** The installer port has two steps, download and check,
  then start, and `install_update` asks the recorder before the first
  and again between them, since the download can take minutes. Nothing
  is downloaded, and no installer starts, while a recording starts, runs
  or stops; the notice says to stop it first. Go Live is asked the same
  way, twice, and a stream that starts, runs or stops refuses the update
  too: Open Record quits for it, which would end the broadcast.
- **The interface.** A notice docks above every tab, as the recovery
  notice does, only when a newer version is offered: What's new opens the
  release page, Update (or Download) acts, Hide hides it until the next
  start. A failed check shows no notice; Settings > Updates shows the
  running version, the switch for the check at startup, Check now, what
  the last check found and how updates come.
- **The setting.** `preferences.json` goes to format version 3 with a
  top-level `check_for_updates` (on by default). Older files read as on
  and are rewritten as version 3 at the next save; a newer format is
  refused as before.

## Consequences

- Open Record opens one connection of its own, to `api.github.com`, at
  start, which the Updates page turns off. The Privacy page says so.
  GitHub sees the request's IP address and time, as for any download.
- `SHA256SUMS.txt` comes from the same release as the installer. The
  check proves the file is the one the release lists and was not damaged
  on the way; it does not prove who published it. Anyone who can publish
  a release on the repository can ship an update. Signing (`TASK.md`
  section 14) and a signature check in `crates/updates` close that gap
  later.
- The unauthenticated API allows 60 requests an hour per address. One
  check per start stays far below it; a failed check is silent.
- The installer is started by the running program; Windows may show
  SmartScreen for an unsigned installer the first time.
- macOS and Linux users install updates by hand from the release page.
- Not verified yet: the installer started by an update, the relaunch,
  and an update from one published version to the next. They need two
  published releases, and publishing stays the owner's decision. The
  request was sent once to the real API over HTTPS: it returned an empty
  list, since nothing is published yet. That proves the TLS setup and
  the response handling, not the parsing of a real release, which is
  tested on samples written from GitHub's documented format; see
  `docs/progress.md`.
