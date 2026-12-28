# ADR-0399: Browser sources on Linux and macOS

- **Status:** Proposed
- **Date:** 2026-12-28
- **Authors:** BuuDevOff
- **Related:** ADR-0313 (browser sources through the system's WebView2),
  ADR-0269 (plugin processes and their limits), ADR-0016 (the virtual camera).
- **Code:** `crates/platform/src/browser_source/` (`chromium/`, `webkit/`,
  `launcher.rs`, `local_files.rs`), `apps/desktop/src/browser_pages.rs`.
- **Supersedes / superseded by:** none. ADR-0313 stays the design on Windows.

## Context

ADR-0313 draws a page in a process of its own, which speaks a small protocol
over its pipes, and has a drawing part for Windows only. The same is wanted on
Linux and macOS: a clear background, the size and rate asked for, the custom
style sheet, reload, no sound, and the same rule on addresses.

A page is untrusted. No browser ships with Open Record, WebKitGTK is LGPL and
is not linked, and nothing of the user's own browser may be read.

## Options considered

- **Linux: link WebKitGTK.** Refused: LGPL, and a large set of libraries that
  must match the distribution.
- **Linux: ship a browser.** Refused: hundreds of megabytes, and security
  updates that would be ours to deliver.
- **Linux: the browser the user has**, driven over the DevTools protocol.
  Chosen.
- **macOS: the system's WebKit.** Chosen: it is part of macOS.

## Decision

### Linux

The page's process looks for Chromium, Chrome, Edge, Brave or Vivaldi in fixed
folders of the system, never through `PATH`, then for Chromium's snap. It
starts it headless, with an empty profile of its own, and speaks to it over a
pair of pipes (`--remote-debugging-pipe`): no port is opened, so no other
program of the computer can drive it. The protocol is our own code; `serde_json`,
`base64` and `png`, in the lock file already, read its messages.

- The browser's sandbox stays on. `--no-sandbox` is never given: where the
  sandbox cannot start, the source says that the page could not be opened.
- Every restriction is acknowledged before the page is asked for. Every
  request of the page, its frames and its workers stops at `Fetch` and passes
  the rule on addresses of ADR-0313, redirects included. Windows, dialogs,
  downloads and permissions are refused.
- Pictures come from the screencast. It drops the last picture of a movement
  when the reader is slow, so one more is taken once the page is still.
- Chromium writes premultiplied colours in the screencast and straight ones in
  a screenshot. As that is not documented, the process draws a half-clear blue
  before the page and looks at what comes back.
- With no browser, the source names the ones that can be installed.

Run on 2026-12-28 with Chromium 156 and Edge 159 of their packages in Debian
12, and with Chrome 159, a Chromium build and Chromium's snap on GitHub's
Ubuntu 26.04. Edge refused to start its sandbox there, whose files that image
changes, and no page was drawn. Brave and Vivaldi were not run.

### macOS

The page's process holds a `WKWebView` with a data store in memory. WebKit
draws a page only while it is in a window on the desktop, so there is one,
without a border, outside every display, under the level of ordinary windows,
in a process with no Dock icon. Pictures are snapshots; unchanged ones are not
sent, and a still page is looked at ten times a second.

- WebKit lets nobody answer for `https`, so the folder of a local page is
  served under `openrecord-page://page/`, not the reserved `https` name of the
  other systems. The page itself is on `https` there and not here, so what a
  browser keeps for secure pages may be missing from a local page on macOS.
- WebKit hands over what any frame asks of that scheme. The folder answers a
  document of the folder, and a navigation that was allowed, and nobody else.
  Which frame asks is read from a property Apple does not publish
  (`_frame`); without it the folder stays closed.
- The rule on addresses is applied to the page and its frames, redirects
  included. What the page loads into itself is limited by WebKit, which reads
  no `file://` address for a page of the web.
- Four more unpublished selectors are used when they are there: to mute the
  page, to keep one pixel for one, to go on drawing out of sight, and to clear
  the background. Without the last, no page is drawn; without the first,
  media with sound does not start by itself.

- The system refuses plain `http` to an application in a bundle, this
  computer's own addresses aside. Seen on macOS 26 with a bundle made for the
  test: `http://neverssl.com/` did not load, and did once `Info.plist` had
  `NSAllowsArbitraryLoadsInWebContent` under `NSAppTransportSecurity`. The
  bundle of Open Record has the key (`tools/release/release.py`): it lets
  through the content of web pages only, never the app's own connections.

### Processes

On Unix a page's process leads a process group, is given no environment, and
is ended with its group. A browser ends when its pipe closes, and the process
when the app's does. On Linux the memory of the group is read once a second and
the page is ended past the limit of ADR-0313.

### Virtual camera

No new decision. The writer of ADR-0016 was run against a real v4l2loopback
device for the first time. It now sets a format when it starts, so a device
that another program feeds is refused then rather than failing in silence.
macOS takes a camera from a signed extension only; the project has no
signature, and the app says so.

## Measurements

Pictures a second of a page that draws 300 moving gradients, asked for 60, on
2026-12-28, in a debug build with light optimisation, without a graphics card:

| Where | 1920×1080 | 800×600 |
| --- | --- | --- |
| GitHub's Ubuntu, the first browser found | 13 to 14 | 25 to 36 |
| GitHub's Ubuntu, Chromium's snap | 14 to 15 | 29 to 35 |
| GitHub's macOS 26, Arm | 25 to 39 | 33 to 45 |

A real computer was not measured.

## Consequences

- Linux needs a browser of the Chromium family. Firefox cannot be used.
- Nothing limits the processor time of a page on Linux and macOS, nor its
  memory on macOS.
- A page on macOS depends on selectors that a later macOS may remove.
- A Flatpak browser is not looked for: none was tried.
- One new crate, `objc2-web-kit` (Zlib OR Apache-2.0 OR MIT), on macOS only.
