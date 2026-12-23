# ADR-0313: Browser sources through the system's WebView2, in a process of their own

- **Status:** accepted (2026-12-23, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 5.2 and 5.3; ADR-0001 (no web view for the
  interface), ADR-0015 (`unsafe` only in the platform crate's FFI
  modules), ADR-0026 (scene file), ADR-0076 (Windows.Graphics.Capture),
  ADR-0269 (processes in a job object), ADR-0271 (one session shared by
  every view).
- **Code:** `crates/domain/src/source/browser.rs`;
  `crates/application/src/ports/browser_page.rs`,
  `services/browser_pages.rs`, `services/scene_sources/inputs.rs`;
  `crates/platform/src/browser_source.rs` and `browser_source/`;
  `crates/storage/src/browser_switch.rs`, `scenes/schema.rs`;
  `crates/ui/src/views/production/scenes/browser_settings.rs`;
  `apps/desktop/src/browser_pages.rs`.
- **Supersedes / superseded by:** none

## Context

Overlays for streams (alerts, goals, chat boxes, timers) are web pages. A
scene needs one drawn as a transparent layer, in the preview and in what
is recorded, streamed and sent to the virtual camera. `TASK.md` 5.3 asks
for an isolated optional component, not a web shell, that can be switched
off.

A web engine is the largest attack surface Open Record could take in. The
owner allowed one on 2026-12-22 under conditions: the system's WebView2
runtime and never an embedded Chromium, the smallest binding that works,
a process of its own started only when a scene holds a browser source,
confined as plugins are, a removable profile, no downloads, pop-ups or
permissions.

## Decision

**A source kind.** `SourceKind::Browser(BrowserSource)`: the page (an
`http` or `https` address, or a file of this computer), a size of 16 to
4096 pixels a side, 1 to 60 pictures a second, and a custom style sheet of
at most 8192 bytes. The collection refuses any other scheme, a user name
in the address, spaces and control characters, whether typed or read from
an imported scene file. An address can hold a token: it is in no log and
no `Debug` text, and the interface shows its site only, outside the field
that edits it.

**One process per page, shared.** `BrowserPages` (application) opens each
page once, for as long as an input of a scene shows it, whatever the
number of views: the previews, every canvas and the virtual camera
subscribe to the same one, as they do to a camera (ADR-0271). An edit
opens another page.

**This program is the page's process.** `openrecord.exe` started with
`--browser-source-host` draws a page and does nothing else: `main` checks
for it before the crash log, the settings or any window. Nothing is added
to the installer. The plugins' launcher starts it (ADR-0269): a job object
that ends it with Open Record, 2 GiB of memory for it and the browser's
processes, half the machine's processor time, a token at low integrity
with no privilege, an empty environment, no handle but its two pipes, and
its profile folder as working folder, the only one it can write. It writes
again the few variables a browser needs, with the user's folders pointed
at its own.

**The pipe.** Messages are a tag, a length and a body
(`browser_source/protocol.rs`). The app sends the page once, then Reload;
the process sends whether it runs, loaded or failed, and pictures as rows
of straight BGRA. The app never takes a size from the process: a picture
of another size, or anything else out of the protocol, ends it. A process
that ends or says nothing for 20 s is started again after 2 s, three
times; then, or past its memory limit, or without a runtime, the source
says so and waits for Reload. A page that did not load is loaded again
every 10 s, and a local file that is not there is looked for as often.

**WebView2 without a window.** The page is hosted in a composition visual
(`CreateCoreWebView2CompositionController`) whose parent is a message-only
window, which cannot be shown, and Windows.Graphics.Capture takes the
visual (`GraphicsCaptureItem::CreateFromVisual`) with its transparency.
Pictures come only when the page changes. They are read back to the
processor and cross the pipe whole: 8 MB for 1080p.

**No new crate.** WebView2's interfaces are not in the `windows` crate.
The two dozen methods used are called by their slot in the interface's
table, numbered from the published IDL (`webview/com.rs`); the platform
crate only gains features of the `windows` crate it has. The runtime is
found as Microsoft's loader finds it, from the updater's registry value,
and its client library is loaded from there.

**What a page may not do.** Before it loads: web messages to the host,
host objects, script dialogs, context menus, developer tools, the zoom
control, browser accelerator keys, saved passwords and form filling are
turned off. New windows, downloads, permissions (camera, microphone,
location, clipboard, notifications), client certificates, sign-in prompts
and links to other applications are refused. The page and its frames load
`http` and `https` only. A local file is not opened as `file://`: its
folder, and nothing else of the disk, is served to that page under a
reserved name. The page takes no input from the user.

**Nothing kept.** The profile is a new folder under the system's
temporary folder, `OpenRecord-browser-source`, removed when the process
ends; one left by a crash is removed at the next page. No cookie or cache
outlives the page.

**Sound is not carried.** The page is muted, and its menu says so.
Otherwise it would be heard through the default output, outside the
mixer, and recorded with the desktop's sound without a control of its own.

**The switch.** "All browser sources" in a browser source's menu closes
every page at once and is kept in `browser-sources.json`. A safe start
keeps them off. A file that cannot be read means off.

## Alternatives

- **The `webview2-com` crate**: MIT, but on another version of the
  `windows` crate (0.62, against 0.101 here), so every type would cross
  between two, and it brings Microsoft's loader as a binary. It remains
  the fallback if the entry point below changes.
- **`CapturePreview`** (a PNG per picture): only documented calls, but it
  encodes and decodes every picture and says nothing of when the page
  changed.
- **A separate executable**: the same isolation, plus a file to build,
  sign, install and update.
- **Shared memory for the pictures**: one copy fewer; it needs a third
  handle for a process that is given two on purpose. To be measured first.
- **A profile that is kept**: overlays carry their state in their address,
  and a kept profile keeps cookies on the disk.

## Consequences

- Browser sources work on Windows with the WebView2 runtime. Without it,
  and on Linux and macOS, the source says so; nothing is installed.
- The client library's entry point
  (`CreateWebViewEnvironmentWithOptionsInternal`) is not documented. Its
  arguments were checked against the code of Microsoft's loader, and its
  presence in runtime 159. A runtime without it counts as missing.
- **The process can read what the user can**, as a plugin can; it writes
  in its own folder only. The page itself is held by the browser's sandbox
  and has no way to the host; a flaw that escapes both could still read
  the user's files. An AppContainer remains ADR-0064's later step.
- Whether the runtime starts at low integrity has not been seen: the
  owner's test below runs under the same launcher and tells. If it
  refuses, the source says the page could not be opened, and the launcher
  needs a level of its own for this process.
- The local page's whole folder can be read by that page, which can also
  reach the web. The user guide says to give an overlay its own folder.
- A 1080p page that moves all the time at 60 pictures a second moves half
  a gigabyte a second through the pipe. This is not measured.
- Settings > Advanced exports, imports and resets `browser-sources.json`
  with the preferences (ADR-0159).

## Tests

- Domain, storage, application: addresses, limits, the scene file and the
  fixture of the version before, sharing, the switch, over a fake engine.
- `crates/platform/src/browser_source/`: the protocol against cut and
  hostile bytes, where a page may go, the profile folders, the process's
  loop over a scripted page, and the watch of the processes (ended,
  silent, lying, over its memory, without a runtime, late to load) over
  real pipes.
- `crates/platform/tests/browser_source.rs`: a real process in the job
  object, the stand-in `openrecord-plugin-probe page`, sends its pictures
  and leaves no folder.
- `apps/desktop`: the preview and the program canvas the app builds draw
  a page over a scene with its transparency (`browser_pages_tests`,
  `recording/windows/browser_inputs_tests`), the page's process played by
  a thread.
- **Not run: WebView2 itself.** No test starts it. The owner runs
  `cargo test -p openrecord-platform --test browser_source -- --ignored
  --nocapture`, which draws a local page through the runtime without a
  window and checks its pixels, its style sheet and its transparency.
