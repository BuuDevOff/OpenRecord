# Threat model

Status: working document, `TASK.md` section 13 ("Threat-model capture,
credentials, browser sources, chat, plugins, updates and local IPC;
minimize privileges"). Written on 2026-12-22 against `main`. It describes
what the code does on that date; a line that names a mitigation names the
file and the item that carry it, so it can be checked. Where nothing in
the code backs a line, the line is listed as a gap.

Related: [`privacy.md`](privacy.md) (what is stored and sent),
[`../../SECURITY.md`](../../SECURITY.md) (how to report a vulnerability),
[`../architecture/plugins.md`](../architecture/plugins.md) (the plugin
threat model in detail), [`../architecture/crash-safety.md`](../architecture/crash-safety.md).

## 1. What Open Record is, for this model

A desktop program that captures the screen, windows, cameras and audio,
composes them, encodes them, writes recordings and sends live streams to
platforms. It runs as the signed-in user, with that user's rights, on
Windows today (Linux and macOS compile on CI and are not used on a
desktop). It has no server of its own and no account system of its own.

Everything listed below is built into the desktop app. Three parts reach
the network only once the user has set them up or asked for them, and none
at launch: the platform sign-in (5.4), which needs an
`oauth-providers.json` the user writes; the titles and categories sent
with that sign-in at Go Live (5.4); and chat (5.6), joined when its drawer
opens.

## 2. Assets

| Asset | Where it lives | Why it matters |
|---|---|---|
| Stream keys, SRT passphrases, the relay's key | OS credential store (ADR-0014, ADR-0085) | Anyone holding one can broadcast as the user. |
| OAuth refresh tokens; access tokens | Refresh: OS credential store. Access: memory only (ADR-0189) | Control of the user's channel through the platform's API. |
| The screen, windows, camera, microphone and application audio | Captured on demand | Private content of the user and of people on calls. |
| Recordings and screenshots | The recordings folder the user chose | The user's content. |
| Settings: scenes, audio routing, destinations, preferences | Per-user settings folder ([`privacy.md`](privacy.md)) | Hold window titles, file paths, device identifiers, channel names and server URLs. |
| What is on screen in Open Record | The app's own window | A streamer's screen is often broadcast: any secret or path drawn there can be seen by viewers. |
| The program the user runs, and its updates | Install folder; `%TEMP%\OpenRecord-update` | Code that runs as the user, and once as administrator (section 5.8). |
| The virtual camera's frames | A shared memory section read by Windows Frame Server | Other apps show these frames as a camera. |

## 3. Who might attack

- **A viewer or chat participant**: sends text (chat) and watches the
  stream. Wants to read a secret off the screen, or to disrupt or
  deface the stream.
- **A network attacker** between the user and a platform, GitHub or a
  relay: reads or changes traffic.
- **A hostile or compromised server**: an ingest server, a relay, a
  platform API, the GitHub release feed.
- **A hostile file**: a scene or settings archive from someone else, an
  image, a video or audio file, a plugin package or manifest.
- **A plugin author**: code the user chose to install.
- **Another local process of the same user**: already has the user's
  rights. Open Record does not try to protect the user's data from it,
  but must not let it gain more than it has (administrator rights, other
  accounts' data).
- **Another account on the same computer**: must not read this user's
  secrets, settings or camera frames.

Out of scope, as in [`SECURITY.md`](../../SECURITY.md): physical access,
a compromised operating system or administrator account, and flaws in
the operating system, drivers or upstream libraries that Open Record
only uses.

## 4. Trust boundaries

1. **The user's screen and the stream.** Everything Open Record draws can
   be captured by Open Record itself and sent to viewers.
2. **Open Record and the OS credential store.** Secrets cross it through
   the `CredentialStore` port only.
3. **Open Record and the disk.** The settings folder (private to the
   user), the recordings folder (the user's choice), the system temporary
   folder (updates).
4. **Open Record and the network.** Ingest servers and the relay (RTMP,
   RTMPS, SRT, WHIP), GitHub (update check and installer), platform OAuth
   and API endpoints, chat servers, the addresses of network sources.
5. **Open Record and other local processes.** The OAuth loopback
   listener, plugin processes over standard input and output, the virtual
   camera's shared memory and its writer mutex, the elevated camera setup
   step.
6. **Open Record and the files it reads.** Settings archives, scene and
   routing files, oauth-providers.json, images, video and audio files,
   recovery journals, plugin manifests.

## 5. Threats per area

Each entry gives the STRIDE class (**S**poofing, **T**ampering,
**R**epudiation, **I**nformation disclosure, **D**enial of service,
**E**levation of privilege), the mitigation in the code, and what is
missing.

### 5.1 Capture

| Threat | STRIDE | In the code | Gap |
|---|---|---|---|
| A capture starts without the user knowing, or works around a permission the system denied. | I | Recordings, the program output and the display pictures open their capture through `open_with_consent` and `permission_for` (`crates/application/src/ports/capture/consent.rs`, ADR-0132; callers in `services/recording.rs`, `services/program_output.rs`, `services/display_pictures.rs`): a denied permission opens nothing and is not retried another way. | The program preview's captures do not call `open_with_consent` (ADR-0132 says they should). The system's own check when a capture opens stays the gate for them. |
| Recording a window the system protects (`WDA_MONITOR`, `WDA_EXCLUDEFROMCAPTURE`, hardware DRM). | I | Open Record records what the capture API delivers (black or nothing) and never works around it; `crates/capture/tests/protected_content_policy.rs` fails the test run on any name of a known way around it. The Windows 11 capture border is left on. | None known. |
| Window titles and file paths are user content and leak through logs. | I | Capture, image and video errors do not repeat a path or a title (`crates/capture/src/still_image.rs`, `image_folder.rs` module comments); window keys hold the executable and class, never the title (ADR-0140). | Window titles are saved as source labels in the scene files ([`privacy.md`](privacy.md)). |
| A hostile image, video or stinger file crashes or takes over the process. | T, D, E | Images: the `image` crate with five formats only, size and pixel limits before decoding (`crates/capture/src/still_image.rs`: `MAX_FILE_BYTES`, `MAX_SIDE`, `MAX_PIXELS`). Video files: Media Foundation (`crates/capture/src/video_file.rs`). | Media Foundation decodes in Open Record's process with the system's codecs. Fuzzing of parsers is a separate open item of section 13. |

| A network source reaches an address the user did not name, or a hostile server attacks the decoder. | I, T, D | Only the address typed is opened, when a view or an output shows its source, with no cookie, token or header of Open Record's (`crates/capture/src/network_video.rs`, ADR-0304). `network_address` (`crates/domain/src/source/network.rs`) accepts `http` and `https` only, so no local file or other scheme reaches Media Foundation. | Plain `http` is accepted: whoever is on the way can read and change the pictures. The server sees the user's IP address, and Media Foundation's client names itself. The stream is decoded in Open Record's process with the system's codecs. |
| The private part of a stream's address leaks. | I | Never logged nor in an error; the menu and the source list show its server only; a name and a password in an address are refused. | The address is kept as typed in the scene files and their exports, a token in it included. |

### 5.2 Credentials (stream keys, passphrases, tokens)

| Threat | STRIDE | In the code | Gap |
|---|---|---|---|
| A secret is written to a settings file or an export. | I | Secrets go only to the OS credential store: `OsCredentialStore` (`crates/storage/src/credentials.rs`), Windows Credential Manager with local persistence (no roaming), macOS keychain, Secret Service; no plaintext fallback on other systems. `destinations.json` and `upload.json` hold no key (`crates/storage/src/upload_settings.rs`). Settings archives never contain a secret (`crates/storage/src/settings_archive.rs`). An SRT URL carrying `passphrase` or `streamid` is refused (`validate_ingest_url`, `crates/application/src/services/destinations.rs`). | A key the user pastes into a server URL path (`rtmp://host/app/KEY`) is saved in `destinations.json` and travels in an archive (ADR-0159 says so). The file is private to the user. |
| A secret reaches a log, an error or `Debug` output. | I | `Secret` (`crates/application/src/ports/destinations.rs`) prints `Secret(<redacted>)` and zeroes its bytes on drop. Store errors are mapped to fixed messages and never formatted, because some carry the secret's bytes (`map_error` in `credentials.rs`). The RTMP endpoint's `Debug` hides the path (`crates/streaming/src/endpoint.rs`). `crates/streaming/tests/secrets.rs` records every log event at TRACE while a server echoes the stream name and checks that neither the key nor the private path appears. OAuth errors carry only a fixed set of codes (`ProviderErrorCode`, `crates/application/src/ports/oauth.rs`). Under every log line, `RedactedLog` (`crates/telemetry/src/log_lines.rs`) takes out what has the shape of a key, a token, a URL path or a named secret. | A short secret logged without its name keeps no shape to know it by. |
| A secret is read off the screen during a stream. | I | Key fields are hidden until Show is pressed and are never copied (`crates/ui/src/components/text_input/buffer.rs`, secret buffers). Since 2026-12-22, update and settings-file errors name the file, not the folder, which names the user's account (`crates/updates/src/installer.rs`, `crates/storage/src/paths.rs` `shown_name`). | Show reveals the key in the window like any field: a streamer who presses it on air shows it. |
| A stream key is read on the network. | I | RTMPS verifies servers with the system's trust store (`crates/streaming/src/tls.rs`, `TlsTrust::Platform`). WHIP sends its token over HTTPS checked the same way, over plain HTTP to this computer only, and never follows a redirection from HTTPS to HTTP (`crates/streaming/src/whip/address.rs`). An SRT stream is encrypted when a passphrase is set (AES, `crates/streaming/src/srt.rs`). | An SRT stream ID always crosses the network in clear, as the protocol has it, and without a passphrase so does the stream. Plain `rtmp://` is accepted for any host, as some services offer only that: the key then crosses the network in clear. The destination form says so under the protocol. |
| Another account reads the secrets. | I | Each OS store is per-user. | None known. |
| Secrets outlive their use. | I | Deleting a destination deletes its secrets first (`delete_secrets`, `crates/application/src/services/destinations.rs`); a settings reset deletes them (ADR-0159). | Uninstalling Open Record leaves the credential store entries and the settings folder (`tools/release/windows/openrecord.iss` has no step for them). |

### 5.3 Streaming and the relay

| Threat | STRIDE | In the code | Gap |
|---|---|---|---|
| A man in the middle reads or changes the stream. | I, T | RTMPS through rustls and the platform verifier with revocation checks (`crates/streaming/src/tls.rs`). | Plain RTMP is not protected. |
| A server's status text injects lines into logs or the UI. | T | Server descriptions are not logged with the stream name (`crates/streaming/tests/secrets.rs`). | None known. |
| One failing destination stops the others. | D | Destinations are isolated (ADR-0023). | None known for this model. |

### 5.4 Platform sign-in (OAuth)

Settings > Accounts connects an account to a saved destination
(ADR-0253), or adds the account's channel (ADR-0370). It offers the
platforms the build is registered with, and those the user named in
`oauth-providers.json`. The listener and the browser open on Connect. At
launch, only a connected Twitch account is checked, with Twitch
(`apps/desktop/src/accounts.rs`, `twitch_checks.rs`).

The token requests of YouTube and Kick pass through the project's server,
which adds the client secret: that server sees the tokens as they pass. That
it keeps none is a promise, not something the app can check. Twitch's never
go through it. The same server gives the client identifiers a new sign-in
uses (ADR-0379). Whoever controls it could name another app on the platform's
page, but not change the addresses, which are in the program.

| Threat | STRIDE | In the code | Gap |
|---|---|---|---|
| Another local process steals the authorization code from the redirect. | S, I | PKCE `S256` (`crates/application/src/services/oauth/pkce.rs`): a code is useless without the verifier, which is kept in memory and sent only to the token endpoint, never through the browser. The listener binds `127.0.0.1` only (`LoopbackRedirectListener`, `crates/updates/src/oauth/listener.rs`), on a port the system picks unless the owner's file fixes one. The `state` is compared in constant time (`constant_time_eq`). | None known. |
| A local process sends a fake callback or holds the connection. | D | A wrong `state` ends the attempt with `StateMismatch`; the request head is capped at 8 KiB and each connection has a 5 s read budget. | A local process can make a sign-in fail. It gains nothing else. |
| The tokens of an account are read or outlive their use. | I | The refresh token goes to the operating system's credential store beside the destination's stream key, and the access token stays in memory (`crates/application/src/services/oauth.rs`). Disconnect revokes the access where the platform offers it, and forgets it here; deleting the destination deletes its token. No token, code or authorization URL is logged or drawn (ADR-0253). | A platform with no revocation endpoint keeps the grant until the user removes it on its own page, as the Accounts page says. No sign-in with a real platform has been made. |
| Endpoints in `oauth-providers.json` point to plain HTTP. | I, S | Only `https`, or `http` to a loopback host, is accepted (`endpoint` in `crates/application/src/ports/oauth.rs`); the file is only read, and its errors never repeat a value (`crates/storage/src/oauth_providers.rs`). | The file may hold a client secret; it is the owner's file, written by hand, outside the settings archive. |

Going live sets the title and category saved for an enabled channel whose
account is connected (`apps/desktop/src/stream_titles.rs`, ADR-0190).

| Threat | STRIDE | In the code | Gap |
|---|---|---|---|
| The access token of a title request reaches another host or a log. | I | HTTPS only, checked with the system's trust store, no redirection followed, at most 1 MiB read; no token, address or body is logged (`crates/updates/src/platform_api.rs`). | None known. |
| A platform's answer attacks the reader. | T, D | A JSON reader of our own with bounded nesting, tested on random input (`crates/streaming/src/provider_metadata/json.rs`, [`fuzzing.md`](fuzzing.md)). | No request to a real platform has been made. |

### 5.5 Browser sources

A browser source draws a web page through the system's WebView2 runtime on
Windows (ADR-0313), its WebKit on macOS, and the user's own browser of the
Chromium family, with an empty profile, on Linux (ADR-0399), in a process of
its own that exists only while a view shows the source. No browser ships with
Open Record. The table is about Windows; the differences follow it.

| Threat | STRIDE | In the code | Gap |
|---|---|---|---|
| A page reads the user's files. | I | The page and its frames load `http` and `https` only (`may_load`, `crates/platform/src/browser_source/policy.rs`); `file://` is refused. A local page is served from its own folder under a reserved name no site can use. | A local page can read every file of its folder and reach the web: an overlay needs a folder of its own, as the user guide says. |
| A page reaches Open Record: its settings, keys or pipes. | I, E | Web messages and host objects are off. The process gets an empty environment, its two pipes and no other handle (ADR-0269); it exits `main` before any setting, log or credential store is opened (`run_host_step`). The app reads pictures of the size it asked for and a few fixed messages; anything else ends the process (`protocol.rs`). | The process runs at low integrity with no privilege, as a plugin does: it writes in its own folder only, but a flaw that escapes the browser's own sandbox could read what the user can. No AppContainer yet. |
| A page opens windows, downloads, asks for the camera or a password, or starts another application. | E, S | All refused or turned off before it loads (`restrict`, `browser_source/webview.rs`). The page is in no window and takes no input. | Written from the reference; not yet seen refused by a real runtime. |
| A page takes the machine's memory or processor, or hangs. | D | The job object caps the page's processes at 2 GiB and half the processor time, and ends them with Open Record. A silent process is killed; restarts are bounded (`session.rs`). | Graphics memory and network use are not limited. |
| A page tracks the user, or leaves data on the disk. | I | Each process starts with an empty profile under the temporary folder, removed at its end or at the next page (`profile.rs`). | The page sees the computer's network address, and can reach the local network, as in any browser. |
| An address with a private token leaks. | I | It is in no log and no `Debug` text; the interface shows its site only. | It is saved in the scene file, and leaves with an exported collection. |
| An imported scene opens a page the user did not choose. | S | Imported addresses pass the same check as typed ones (`BrowserSource::problem`). "All browser sources" turns every page off, and a safe start opens none. | Importing a scene and showing it opens its pages without asking. |

On Linux and macOS:

- The browser's own sandbox is on, and Open Record adds none: outside it, the
  page's process has the user's rights. It gets no environment variable and no
  other handle than its pipes.
- On Linux the browser is driven through two pipes, never a port. Every
  request of the page, its frames and its workers passes the same rule on
  addresses, redirects included.
- On macOS a local page's folder has a scheme of its own, answered to the
  documents of that folder only.
- Nothing limits the processor time. On Linux the memory of the page's
  processes is read once a second and ended past 2 GiB; on macOS it is not
  limited.
- On Linux the empty profile is in the user's cache folder, or in the snap's
  own folder for Chromium's snap, and is removed at the page's end.

### 5.6 Chat

Opening the chat drawer joins the chat of each enabled Twitch destination
(ADR-0214, ADR-0255) over TLS (`irc.chat.twitch.tv:6697`), with the
account connected to it, whose token is sent as the chat is joined, or
anonymously without one; and of the YouTube and Kick ones whose
account is connected, over HTTPS (`crates/updates/src/chat_api/`,
ADR-0305). Nothing is joined at launch. A message is sent only on the
user's press of Send, to the channels chosen, with the account connected
to each. Emote pictures and avatars are off at start; turned on in the
drawer, they are read over HTTPS from Twitch's emote server and YouTube's
picture server only (`crates/updates/src/chat_pictures.rs`).

| Threat | STRIDE | In the code | Gap |
|---|---|---|---|
| A chat message spoofs the interface, hides text with bidirectional or control characters, or floods the screen. | S, T, D | `display_text` (`crates/domain/src/chat/sanitize.rs`) drops controls, bidirectional overrides and invisible formatting, caps combining marks and length; the panel draws only lines that went through it (`crates/application/src/services/chat/lines.rs`) and interprets no markup. The history is bounded (`MAX_HISTORY_CAPACITY`, `crates/domain/src/chat/limits.rs`). | None known. |
| A link in chat leads viewers to a hostile site. | T | The panel draws a link as plain text and opens none. The user can hide messages with links (`crates/domain/src/chat/links.rs`, `filter.rs`, ADR-0214). | The filter is off until the user sets it. |
| A chat picture tracks the user or attacks the decoder. | I, D | Off by default. A fixed list of hosts, HTTPS only, no cookie or token, bounded sizes; a reference that names another host is not read (`crates/updates/src/chat_pictures.rs`). | The emote server sees the user's IP address. Pictures are decoded in Open Record's process. |
| Open Record sends too fast and gets the account locked. | D | `RateLimiter` (`crates/domain/src/chat/rate_limit.rs`) keeps outgoing messages under each provider's cap. | The caps of the adapters that write (ADR-0305) were not checked against each platform's page. |
| A message typed by the user carries a second command to the chat server. | T | A message is one line: control characters become spaces before it is sent (`crates/streaming/src/chat/twitch.rs`, test `a_linked_account_writes_and_sees_its_own_message`). | None known. |
| An account's token leaks. | I | Asked for before each use, sent over TLS to its own platform's host with no redirect followed, never logged (`crates/updates/src/chat_api.rs`). | It is in the process's memory while used. |
| Chat text, user names and the channel reach logs. | I | The Twitch adapter and the panel log counts and outcomes, not text, names or channels (ADR-0214). | No test records the log while a chat runs. |

### 5.7 Plugins

The app opens the plugin host at launch (ADR-0256) and starts only the
plugins the user turned on, after a prompt that lists every permission
they ask for and grants all or none, and none in safe mode. The build ships no plugin and trusts no publisher's
key. It trusts one registry, the project's, by its address and the key that
signs its list; the user's trust file can name another in its place. The list is
read only when they ask, in the Marketplace or in Settings > Plugins
(ADR-0320, ADR-0346, ADR-0448).

The full plugin threat model is in
[`../architecture/plugins.md`](../architecture/plugins.md) and ADR-0064;
the way from an author to a running plugin, a registry included, is in
[`plugin-supply-chain.md`](plugin-supply-chain.md).
What the code does today:

| Threat | STRIDE | In the code | Gap |
|---|---|---|---|
| A plugin reads Open Record's memory or secrets. | I, E | No native plugin code is loaded into Open Record's process. A component plugin runs there in wasmtime's sandbox, linked only to the interfaces it was granted, with no file, network or clock (`crates/plugins/src/component.rs`, ADR-0311). Other plugins are separate processes speaking a versioned protocol on standard input and output (`crates/plugins/src/process.rs`, ADR-0215). The process starts with a cleared environment, in its own data folder, with standard error dropped. | On Windows a plugin process runs in a job object of its own, inherits only its two pipes and holds a lowered token: no privilege, no administrator, low integrity, so it writes in its own data folder only and cannot reach into the user's other programs (`crates/platform/src/plugin_launcher/rights.rs`, ADR-0269). It can still read what the user can read. There is no AppContainer. A flaw in wasmtime would expose Open Record's own memory to a component: its advisories have to be followed. |
| A plugin floods or hangs the host. | D | Frames are capped at `MAX_FRAME_BYTES` (64 KiB) and text fields at fixed sizes (`crates/plugin-kit/src/protocol.rs`); bounded queues, quotas (`quota.rs`) and a supervisor with restarts and back-off (`supervisor.rs`, `lifecycle.rs`). On Windows a job object per plugin holds it to its manifest's memory, a hit stopping it as a *limit* fault, caps it at half the processor and ends it with Open Record, crash included (`crates/platform/src/plugin_launcher.rs`, ADR-0269). | No memory or processor limit on Linux or macOS. |
| A plugin asks for more than the user allowed. | E | The capability gate is checked before each link and call (`crates/plugins/src/gate.rs`); manifests are decoded strictly (`crates/plugins/src/manifest.rs`). | The gate binds the plugin only through the protocol; it does not stop what the process does with its own rights (see the first row). |
| A tampered or unsigned package is installed. | T, S | A package is vouched for when its manifest is in the registry's signed list or signed (Ed25519) by a key of the user's `plugin-trust.json`, for the identifiers that key may sign. Any other installs only after a warning and a box to tick, and only the manifest accepted then starts (ADR-0448). Every file has its size and SHA-256 (`crates/plugins/src/package.rs`, ADR-0233). It is checked and shown before anything is written, checked again as it is copied, refused if it is no longer the one shown (ADR-0290), and checked at every start. | The registry's key is on the site's server: whoever takes it over can sign a list. A withdrawn version goes on running until the user refreshes the list. A user can accept a hostile plugin. Whoever can write the trust file can already run programs as the user. |

### 5.8 Updates and installation

| Threat | STRIDE | In the code | Gap |
|---|---|---|---|
| The update check tracks the user. | I | The request carries no token, cookie, version or identifier, and a fixed user agent (`crates/updates/src/lib.rs`, `http.rs`). The check can be turned off, and debug builds never check. | GitHub sees the user's IP address and the time of the check. |
| A network attacker serves a different installer. | T | HTTPS only for both requests, verified with the system's trust store (`crates/updates/src/http.rs`). The installer's SHA-256 must match the line of the same release's `SHA256SUMS.txt`; a mismatch deletes the file and starts nothing (`crates/updates/src/installer.rs`, tests `an_installer_that_does_not_match_its_checksum_is_deleted_and_not_started`). File names that could leave the download folder are refused (`is_plain_file_name`). | Anyone who can publish a release on the repository can ship an update: nothing is signed (ADR-0035, ADR-0036). Code signing and a signature check are `TASK.md` section 14. |
| The checked installer is swapped before it starts. | T, E | The installer is written to the user's own temporary folder. | It is not checked again just before it starts. Only a process of the same user can write there, so this gives that process nothing it did not have, unless the installer is then elevated (next row). |
| The elevated camera setup step runs or installs code chosen by a same-user process. | E | The step is Open Record's own executable relaunched with `runas` and one of two fixed command lines; it takes the camera DLL only from next to the running executable, checks it is a PE file for the right machine with the two expected exports, and installs the bytes it checked (ADR-0033, `crates/virtual-camera/src/setup`). It refuses group SIDs and logs no path or SID. | The release installer puts Open Record in `Program Files` (ADR-0371), or in a folder a person chose that it checked and locked the same way (ADR-0469, next row): the user's processes cannot write either. The risk stays for the portable `.zip` and for the installer itself in the download folder: a same-user process can replace the executable or the DLL there before the user accepts the prompt, and its code then runs as administrator or is loaded by Frame Server. Neither is signed yet. |
| The installer is made to install, with administrator rights, in a folder a same-user process controls, which then holds what the camera setup step runs. | T, E | The folder reaches the elevated step as one encoded word of its command line, and the step trusts none of it (`apps/setup/src/place.rs`, `windows_place.rs`, ADR-0469). It takes only a whole path on a fixed NTFS disk that ends with `Open Record`, outside Windows' folders and the accounts' folders. It opens every folder of the path from the top of the disk without following links, refuses links, short names and substituted drives by the name Windows gives for the open folder, and refuses any folder above that an account other than the system or the administrators owns, can rename or delete, or can re-permission. It makes the folder with the permissions of `Program Files` in the same call and reads them back; a folder that exists must already be closed to other accounts and hold nothing or an installation of ours. Every folder stays open, unshared for delete, until the step ends, so none can be swapped. The permissions of each written file are read before the installation is listed. The folder is remembered in `HKLM` only, and checked again at every update and uninstall; a folder that no longer passes is not used. Tests: the table of paths, `step_place_tests.rs`, and `windows_place_tests.rs` on real folders, junction and short name included. | The elevated run itself is checked on the release runner (`check-installer.ps1`, part 4) and by hand (`docs/owner-checks.md`), never by a development session. An administrator who later opens the folder's permissions to accounts is not noticed until the next update, which then installs in `Program Files` and takes the folder off the PATH. Windows reports some USB disks as fixed: such a disk passes the check of the disk, not less of the folder checks. An installer older than ADR-0469 run over a chosen folder installs in `Program Files` and leaves the chosen folder's files and PATH entry, still writable by administrators only. |
| Open Record runs with more rights than it needs. | E | It asks for administrator rights only for the camera setup step. GPUI's `windows-manifest` feature, on in `crates/ui/Cargo.toml`, carries a manifest with `requestedExecutionLevel asInvoker`. The release workflow reads the released programs and fails when one asks for more rights than the user's, or loads a library a clean Windows does not have (`cargo run -p xtask -- check-program`, ADR-0325). | None known. |

### 5.9 Local IPC

| Channel | Threat | STRIDE | In the code | Gap |
|---|---|---|---|---|
| OAuth loopback listener | See 5.4. | S, D | See 5.4. | See 5.4. |
| Plugin standard input and output | A plugin sends malformed or oversized frames. | T, D | Strict decoding, size caps, arrays refused (`crates/plugin-kit/src/protocol.rs`). | None known. |
| Browser source pipes (standard input and output of a page's process) | A process whose browser was taken over sends malformed, oversized or lying messages. | T, D | A picture is read only at the size the app asked for, any other body is at most 64 KiB, and an unknown message ends the process (`crates/platform/src/browser_source/protocol.rs`, test target `fuzz_browser_protocol`). | A picture can show anything a page can. |
| One-instance names (`Local\`, a mutex and events, ADR-0314) | A local process takes the names or answers in Open Record's place. | S, D | They carry no data: a start can only ask the running window to come forward, in safe mode or not. They belong to the user's session, the name holds a digest and nothing of the user, and an instance that does not answer is passed over (`crates/platform/src/single_instance.rs`). | They have default security: a process of the same session that takes the names first and answers keeps Open Record from starting. It gains nothing else. |
| Virtual camera frame ring (`Global\OpenRecord.VirtualCamera.v1`) | Another account or a low-integrity process reads or writes the frames. | I, T | The section is created with an SDDL descriptor: SYSTEM and LOCAL SERVICE full access, each allowed user read and write, a protected DACL and a medium mandatory label against low-integrity and AppContainer processes (`ring_sddl`, `crates/virtual-camera/src/shared/security.rs`). SIDs from the registry are parsed strictly so a value cannot add an entry (test `malformed_and_injected_sids_are_rejected`). | Every allowed user can write frames that every other allowed user's apps show as the camera: by design, between accounts the administrator allowed. |
| Virtual camera writer mutex (`Global\OpenRecord.VirtualCamera.v1.Writer`) | Another account creates the mutex first and holds it. | D | The app reports "already used by another Open Record instance or Windows account" (`WriterLock::claim`, `crates/virtual-camera/src/windows/session.rs`). | The mutex is created with default security, so any process of any account can take the name and keep the camera from starting. |
| Logs (standard output) | Remote text (server messages, release tags) with control characters rewrites the terminal. | T | Logs go to standard output only; a Windows release build has no console. Control characters are written as escapes under every log line (`RedactedLog`, `crates/telemetry/src/log_lines.rs`, test `remote_control_characters_are_escaped`). | None known. |

### 5.10 Files at rest and files read

| Threat | STRIDE | In the code | Gap |
|---|---|---|---|
| Another account reads the settings. | I | On Unix the settings folder is created `0700` and files `0600` (`create_private_dir_all`, `create_temp`, `write_new` in `crates/storage/src/atomic.rs`). On Windows `%LOCALAPPDATA%` is private to the user by its default permissions. | The Unix modes are compiled on CI and not tested on a desktop. |
| A crash leaves a half-written settings file. | T, D | Every settings write is atomic: temporary file, sync, rename (`crates/storage/src/atomic.rs`); a corrupt file is moved aside, never overwritten (`crates/storage/src/claim.rs`). | None known. |
| A hostile settings archive or scene file. | T, D | An import is read as untrusted: at most 64 MiB, format and version checked, each file through its own reader in a scratch folder, as a dry run (`crates/storage/src/settings_archive.rs`). Scene, routing and provider files refuse unknown formats and versions. | A scene file can name any file path for an image or video source; opening the scene then reads that file. That is the feature, but an archive from someone else should be treated like any document from them. |
| A damaged recording or journal crashes the recovery scan. | D | Journals are CRC-checked line by line and the longest valid run is kept (`crates/recovery/src/journal.rs`); a scan never writes or removes anything (`crates/recovery/src/dismissal.rs`). | Fuzzing of the BMFF and EBML readers (`crates/recovery/src/bmff.rs`, `ebml.rs`) is a separate open item. |

### 5.11 Logs, crash reports, telemetry

| Threat | STRIDE | In the code | Gap |
|---|---|---|---|
| Logs leak secrets, paths or personal data. | I | Logs go to standard output only; there is no log file (`apps/desktop/src/main.rs` installs a `fmt` subscriber; Settings > Privacy and Advanced say so). Secrets: see 5.2. Settings-file errors name the file only. The desktop logs only the file name of a settings file moved aside. Every line goes through `RedactedLog` first (`crates/telemetry/src/log_lines.rs`), with the rules of a crash log except that a quoted text is read, not removed. | Logs can hold names the user typed (audio input names, recording titles) and hardware names (graphics adapters). Crash logs: `crates/telemetry/src/crash_log.rs` writes a redacted file per panic (`crates/telemetry/src/redact.rs` removes the home folder, user and computer names, quoted strings, URL paths, absolute paths, named secrets and token-shaped words) and keeps the newest 10; the desktop app installs its hook first thing at start (ADR-0265). The redactor says what it cannot catch: unquoted titles or names written as plain words. |
| Data leaves the computer without consent. | I | Only crash and error reports, performance statistics and usage statistics are sent, and only once the user said yes, to the question of the first start or to each switch of Settings > Privacy: three switches, three files, off without an answer (ADR-0377). An alpha or a beta stays closed until the three are allowed, and sends nothing meanwhile (ADR-0380). The reports are asked again after an older yes, checked before each report, limited to what happens afterwards (`apps/desktop/src/reports.rs`, ADR-0367). The statistics are measured only while allowed and hold no text the user typed (`apps/desktop/src/performance.rs`, ADR-0368, ADR-0369); a no deletes what waits to be sent, and the last summary can be read on the page. HTTPS only, no redirect, no identifier (`crates/updates/src/fault_reports.rs`, `performance_reports.rs`). | A report holds what the redactor misses (row above). A rare set of parts could show that two statistics come from the same computer. The project's server sees the IP address of the connection; that it does not keep it is a promise, not something the app can check. |

### 5.12 Sound from the network

An audio source can be the live sound a server of the user's choice
serves (ADR-0323): Open Record connects to the address typed, over plain
HTTP, while the source is in the routing. It listens on no port.

| Threat | STRIDE | In the code | Gap |
|---|---|---|---|
| A server sends a malformed or endless answer. | T, D | The head, a chunk's size line and what is skipped before the samples are bounded, no declared length allocates, and only WAV samples are read, clamped to +12 dB, a value that is no number as silence (`crates/audio/src/network/http.rs`, `connection.rs`, `crates/audio/src/files/wav.rs`). A server that sends a file as fast as it can is refused, and one that sent something else is left alone for 10 s. | None known. |
| A secret in the address is saved or logged. | I | An address with a user name or a password is refused (`NetworkSource`, `crates/domain/src/audio_routing/network.rs`); errors and logs name no address. | A token in the path or the query is saved in `audio-routing.json`, as in any address. |
| Someone on the network hears or changes the sound. | I, T | The page says the sound crosses the network in the clear. | Plain HTTP only. |

## 6. Privileges

What each part runs with, on Windows:

| Part | Rights | Why |
|---|---|---|
| `openrecord.exe` | The signed-in user, medium integrity | Capture, audio, files, network. |
| Camera setup step (`openrecord.exe --vcam-install` / `--vcam-uninstall`) | Administrator, once per change, after the system prompt | Writes `HKLM` and `Program Files` (ADR-0033). |
| Camera media source DLL | Loaded by Frame Server (LOCAL SERVICE) | Windows' virtual camera design. |
| Plugin processes (only those the user turned on) | The signed-in user, low integrity, no privilege | ADR-0256, ADR-0269; reads as the user, writes in its data folder only. A component plugin starts no process: it runs in a sandbox (ADR-0311). |
| Browser source processes (one per page shown) and the browser's own | As a plugin process, and the page itself in the browser's sandbox | ADR-0313. |
| The release installer, its window | The signed-in user | `apps/setup` (ADR-0371); it takes libraries from the system folder only. |
| The release installer, its step (`--setup-install`, `--setup-uninstall`) | Administrator, once per installation, after the system prompt | Writes `Program Files` or the folder a person chose, the shortcuts and Windows' list of programs. Two fixed command lines; the first may carry one more word, the chosen folder, which the step checks by itself (ADR-0469). It installs only the files inside itself. |

Rules for new code (from the mitigations above):

1. No new elevated step. The camera setup and the installer are the only
   ones.
2. Secrets only through the `CredentialStore` port, inside `Secret`, and
   never in a format string; a new path that carries one gets a capture
   test like `crates/streaming/tests/secrets.rs`.
3. No path, window title, device name or chat text in a log line or an
   error message that is logged or drawn; name the file or the kind of
   thing instead.
4. Settings go through `crates/storage/src/atomic.rs`, so they stay
   private and atomic.
5. A new listening socket binds the loopback interface only and is
   added to section 5.9.
6. A new process gets a cleared environment and only the handles it
   needs, as the plugin launcher does (`crates/platform/src/plugin_launcher.rs`).

## 7. Gaps, most serious first

1. Updates are not signed (5.8): whoever can publish a release can ship
   one. Owner decision and `TASK.md` section 14. Plugin packages are
   checked, and the user is warned of those nobody vouches for (5.7). The
   key that signs the registry's list is on the site's server.
2. The elevated camera setup trusts files in a per-user, user-writable
   install folder (5.8). Owner decision.
3. Plugin processes (5.7) and those of browser sources (5.5) read what
   the user can read. On Windows they
   run at low integrity in a job object that limits their memory and
   processor and ends them with Open Record (ADR-0269). Only component
   plugins run in a sandbox (ADR-0311).
4. Plain RTMP sends the stream key in clear (5.2, 5.3); the destination
   form warns of it. Some services offer nothing else.
5. A stream key pasted into a server URL is saved in the settings and in
   archives (5.2).
6. The virtual camera's writer mutex can be taken by another account
   (5.9).
7. Uninstalling leaves secrets and settings behind (5.2).

## 8. Keeping this current

Change this document in the same commit as code that adds a network
connection, a listening socket, a process, an elevated step, a file
outside the settings folder, or a new place a secret goes. Each mitigation
here names a file and an item: if one is renamed, update the line.
