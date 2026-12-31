# Privacy model and data retention

Status: `TASK.md` section 13, "Document privacy model, data retention and
vulnerability reporting". Written on 2026-12-22 against `main`; it
describes the code on that date. Settings > Privacy in the app says the
same things in short; if the two ever differ, the code decides and both
are corrected. The page used to say scenes are saved in `scenes.json`;
since 2026-12-22 it names `scene-collections/`, where the app saves them.

Related: [`threat-model.md`](threat-model.md),
[`../../SECURITY.md`](../../SECURITY.md).

## Principles

1. **Local first.** Open Record has no account of its own, and works
   without the project's server. Everything it keeps stays on the computer, in the places listed below.
2. **No usage data without a yes.** Open Record never sends what the user
   records, streams or types. Reports of its crashes and errors (ADR-0367),
   performance statistics (ADR-0368) and usage statistics (ADR-0369), are sent only once the user said
   yes: to the question of the first start, or to each of them in Settings > Privacy (ADR-0377). An
   alpha or a beta stays closed until then (ADR-0380). The
   same page shows the crash logs kept here, opens their folder and
   deletes them (ADR-0344).
3. **Nothing leaves without an action of the user or a setting they can
   turn off.** Each connection is in the next section.
4. **Secrets live in the operating system's credential store**, never in
   a settings file, a log, an export or on screen unless the user presses
   Show.

## What is sent, to whom, and when

| What | To | When | Carries |
|---|---|---|---|
| Update check | GitHub's API for the Open Record repository, or its releases page when the API asks to wait (ADR-0378) | At start, unless turned off on the General or Updates page; or when Check now is pressed. A development build and the `0.0.0` version never check. | A fixed user agent; no account, token, cookie, version or identifier (`crates/updates/src/lib.rs`). GitHub sees the IP address and the time. |
| Installer download | The asset URLs of the release GitHub lists | Only when Update is pressed | The same: no identifier. |
| Crash and error reports | The project's server, `api.openrecord.studio` | Only while Send crash and error reports is on: crash logs written since it was turned on, at the next start, those of native crashes and of runs that ended without closing included (ADR-0470); errors as they happen, each once a run and 20 at most, and never a warning (ADR-0417), among them an interface that did not answer for 10 s or 60 s and a start in safe mode with its reason. Never from a development build. | Crash or error, the versions of Open Record and Windows, the part of the app, the message, the backtrace, the last lines of the log, redacted like the crash logs; no identifier or cookie (`apps/desktop/src/reports.rs`, ADR-0367). For a native crash: the exception's code or the signal, and the file names of the program's modules with offsets, never a path. For every crash: what the run was doing, in words from a fixed list, and how long before. For a run that ended without closing: those words (`crates/application/src/services/breadcrumbs.rs`), how long it ran, and on Windows the exception's code, module file name and offset the system recorded of that process. The server sees the IP address and does not keep it; it keeps the report 90 days. What redaction misses is in it: a name written as plain words, or typed by the user for an audio input. |
| Performance statistics | The project's server, `api.openrecord.studio` | Only while Send performance statistics is on: one summary for each recording or stream of 30 seconds or more, sent once nothing is recorded or streamed any more, or at a later start. Never from a development build. | How it ran, and on what: every field is in [What the statistics hold](../telemetry.md), and Settings > Privacy shows the last summary to the letter. No title, name, path, address or identifier of the user or computer, no cookie; of a destination, its protocol and kind of platform only (`apps/desktop/src/performance.rs`, `crates/updates/src/performance_reports.rs`, ADR-0368, ADR-0369). The server sees the IP address and does not keep it; it keeps the summary and its day 25 months, long enough to compare a version with the same season a year before. A rare set of parts could still show that two summaries come from the same computer. |
| Usage statistics | The project's server, `api.openrecord.studio` | Only while Send usage statistics is on: at a start and as something is done, once a minute at most, also during a recording or a stream; or after an hour with nothing but time to tell. Never from a development build. | Totals: starts, recordings, streams, clips, minutes, ends that were not normal; the language and theme chosen; the versions of Open Record and Windows. The fields are in [the same page](../telemetry.md#usage-statistics). No identifier: a start is not a person. The server adds them to its totals of the day, kept 25 months, and of the hour, kept three days (ADR-0381). |
| Live streams | Each destination turned on, and the relay if one is set and on | Only after Go Live | The program's video and audio; each stream key only to its own server. |
| Chat | The chat server of each enabled Twitch destination (`irc.chat.twitch.tv`); for a YouTube or Kick destination with an account connected, that platform's API (`www.googleapis.com`, `api.kick.com`) | Only after the chat is opened | The channel's name and, with an account connected, its token and the messages you send. Twitch is read anonymously without an account (ADR-0255, ADR-0305). The platform sees the IP address. |
| Stream titles and categories | The API of the platform of each enabled channel with a title or category saved and an account connected (`api.twitch.tv`, `youtube.googleapis.com`, `api.kick.com`, `api.x.com`) | After Go Live, once the stream runs | The title and the category, with the account's access token, to that platform only (`apps/desktop/src/stream_titles.rs`, ADR-0190, ADR-0348). |
| Plugin registry | `openrecord.studio`, or the `https` address the user's `plugin-trust.json` names in its place; a package of the project's registry is downloaded from GitHub (ADR-0448) | Only when Read the list, Refresh the list, Install or Update is pressed in the Marketplace, or Check for updates or Update to… in Settings > Plugins | The path of the file asked for and a fixed user agent; no cookie, token or version (`crates/updates/src/folder.rs`, ADR-0320). |
| Pictures and figures of the Marketplace | `openrecord.studio`; nothing with a registry of the user's own | Only when Read the list or Refresh the list is pressed in the Marketplace | The path of the answer, then of each picture not on the disk yet, whatever the user looks at, and a fixed user agent; no cookie, token or version, and nothing about the plugins installed. The site sees the IP address (`crates/updates/src/showcase.rs`, ADR-0453). |
| Emote pictures and avatars | Twitch's emote server and YouTube's picture server | Only once turned on in the chat | The picture's address; no cookie or token (`crates/updates/src/chat_pictures.rs`). |
| Sound from the network | The `http://` address the user typed for an audio source | From when the source is added, and at each start while it is in the routing | The path of the address and a fixed user agent; nothing of the user's. The server sees the IP address. The sound it sends is not encrypted (`crates/audio/src/network/`). |
| Pictures from the network | The `http` or `https` address the user typed for a network source | While a view or an output shows the source, and again when it ends; also when an imported scene shows one | What Windows' own media client sends to a site: the path of the address and the name of that client; nothing of Open Record's (`crates/capture/src/network_video.rs`, ADR-0304). The server sees the IP address. |
| Platform sign-in (OAuth) | The platform's own endpoints; for YouTube and Kick, `api.openrecord.studio`, which adds the app's secret and passes the request on to `oauth2.googleapis.com` or `id.kick.com` (signing out of YouTube goes to Google directly). On Connect, the same server is first asked for the app's public client identifiers | On Connect, Refresh and Disconnect on the Accounts page; whenever the chat, while it is open, or a title set at Go Live needs an access token and the one in memory is missing (after a restart) or about to expire; and with a Twitch account connected, at start and every hour, to ask Twitch whether the sign-in still holds | The authorization code and the tokens, the stored refresh token included (ADR-0189, ADR-0253, ADR-0370, ADR-0379). The request for the identifiers carries nothing about the user; the server sees the IP address. The relay stores and logs none of it: no code, token, account or address. |
| Adding a channel | The API of the platform signed in to (`api.twitch.tv`, `youtube.googleapis.com`, `api.kick.com`) | On Connect on a platform's row; on YouTube also at Go Live, to open the broadcast | The access token, and on YouTube the name, title and time of the stream and broadcast it makes. The channel's name and key come back and stay on the computer (ADR-0370). |
| What a plugin sends | Whatever the plugin contacts | While a plugin the user turned on runs | Not controlled by Open Record for a plugin that is a program, with the user's rights (ADR-0256). A component plugin runs in a sandbox without the network (ADR-0311). None ships with the app. |
| Pages of browser sources | The site the user typed, and whatever that page loads | While a scene shows the source, and again when it is reloaded; also when an imported scene shows one | What a browser sends to a site: the computer's network address and the browser's version. No cookie from an earlier time (ADR-0313) |
| Release and help pages | The system's browser | When the user clicks the link | Whatever the browser sends. |

Built but not used by the app on the date above, so nothing is sent
through them yet:

- **Upload measurement** (ADR-0179): no adapter is written.

## What is kept on this computer

### The settings folder

Where it is (Settings > Advanced says the same):

- Windows: `%LOCALAPPDATA%\OpenRecord`
- macOS: `~/Library/Application Support/OpenRecord`
- Linux: `$XDG_CONFIG_HOME/openrecord`, or `~/.config/openrecord`
- the `OPENRECORD_CONFIG_DIR` variable replaces it.

On Windows the folder is private to the user by the default permissions
of `%LOCALAPPDATA%`; on Unix Open Record creates it `0700` and writes its
files `0600` (`crates/storage/src/atomic.rs`). Files are replaced
atomically, so a crash leaves the old or the new contents.

| File | Holds | Personal data in it | Kept until | In a settings archive |
|---|---|---|---|---|
| `preferences.json` | Appearance, update check on or off, recordings folder, file name pattern, file splitting, canvases, shortcuts, disk space thresholds, virtual camera name, main window placement, folder of repaired copies, size of the emergency reserve, days files are kept | The paths of the recordings folder and of the folder of repaired copies | Changed or reset | Yes |
| `workspace.json` | Layout of the Production tab, and where its panels' own windows were | The identifiers the system gives the displays those windows were on | Changed or reset | Yes |
| `scene-collections/` (one file per collection, and `current`) | Scenes, sources, their filters and transitions | Source labels, which for a window source is the window's title; executable names and window classes; paths of image, video, slideshow and stinger files; the text of text sources | Deleted in the app, or reset | Yes |
| `scenes.json` | The single scene file of older versions | As above | Left as it was after it is copied into `scene-collections/` once; Open Record does not delete it | Yes, while it exists |
| `audio-routing.json` | Inputs, buses, tracks, effects, monitoring | Names the user gave to inputs; audio device identifiers and device name hints; executable names of captured applications; paths of audio files; addresses of network sounds, never with a password | Changed or reset | Yes |
| `destinations.json` | Destinations: platform, channel name, protocol, server URL, on or off; a profile identifier | Channel names; a server URL, and any key the user pasted into it | Changed or reset | Yes |
| `upload.json` | The upload the user entered and the relay's URL | The relay URL | Changed, or reset with the destinations | Yes, with the destinations |
| `studio.json` | Studio mode: on or off, the scene and the transition of each canvas, by number | None | Changed, or reset with the scene collections | Yes, with the scene collections |
| `automation.json` | The rules of Automation, with the names of programs and the parts of window titles you wrote in them, and the names of the scenes, sources and sounds they use | Names of programs and window titles | Changed, or reset with the scene collections | Yes, with the scene collections |
| `audio-buffers.json` | The buffer size chosen for each audio input, by number | None | Changed, or reset with the audio routing | Yes, with the audio routing |
| `data/clips.json` | The favourite clips, the clips saved (their size and date) and the programs seen in full screen while clips were on, with the names the user gave them (ADR-0389) | The paths of the clips; the file names of programs, never a window title | A program until **Forget** or 200 newer ones; a clip that is no favourite until it is deleted in the app, or found gone when a space limit is applied | No |
| `data/library.json` | What the recordings library read of the finished recordings of the 8 folders listed last: size, dates, length, tracks (ADR-0322) | The folders' paths and the recordings' file names | A recording leaves it at the next list after it is gone from its folder; deleting the file loses nothing | No |
| `oauth-providers.json` | The owner's platform registrations (client identifier, possibly a client secret) | None about the user | Written and removed by hand; Open Record only reads it | No |
| `pending-settings.json` | An import or reset waiting for the next start | As the files it holds | Applied and removed at the next start | No |
| `<file>.corrupt-<seconds>`, `<file>.import-<seconds>`, `<file>.reset-<seconds>`, `<file>.v<version>` | A damaged file moved aside, the copy kept before an import or a reset, or the file of another version of Open Record, kept before the first save replaces it | As the file it copies | Never deleted by Open Record: they are the user's backup | No |
| `<file>.last-v<version>` | The last settings file in an older format version, which the version of Open Record before an update still reads; one per version | As the file it copies, a channel or a layout removed since included | The next file kept in the same version replaces it; otherwise never deleted by Open Record | No |
| `crash-logs/crash-<ms>-<pid>-<n>.log` | One redacted report per crash: version, system, thread, place, message, backtrace, last lines of the log, what the run was doing (`crates/telemetry/src/crash_log.rs`), written by the hook the desktop app installs first thing at start (ADR-0265). Also one per native crash, written by a handler of the system's exceptions or signals with the file names and offsets of the program's modules, and one per run that ended without closing, written by the next start (ADR-0470). Written whatever the answer about the reports. | What redaction misses: a name or title written into a panic message as plain words; the file name of a module another program loaded into Open Record | The newest 10 are kept; older ones are removed. Deleted on the Privacy page, or by age once the user turned that on there (ADR-0344) | No |
| `runs/run-<ms>-<pid>.txt` | Only when the reports are allowed at the start. The run in progress: version, start, process number, what it is doing in words from a fixed list and since when, last sign of life (`crates/telemetry/src/run_file.rs`, ADR-0470) | When Open Record was started | Removed when Open Record quits; one left by a run that ended without closing is read and removed by the next start, the newest 4 at most | No |
| `runs/run-<ms>-<pid>.log` | Only with the file beside it. The last lines of that run's log, redacted as every log line, 96 KiB at most | What redaction misses in a log line | As the file beside it | No |
| `start-history.txt` | How many starts in a row did not settle, for safe mode (ADR-0219) | None | Set back to zero once a run has been up 30 s or exits cleanly | No |
| `removed-destinations.txt` | The numbers of the destinations removed while the audio routing was closed (a safe start, or a file that could not be read) | None | Removed at the next start that opens the routing | No |
| `telemetry-consent.txt` | The answer of Settings > Privacy's switch for the reports, `reports` or `off` (an `on` of an older version is read as `off`) | None | Changed by the switch | No |
| `performance-consent.txt` | The answer of Settings > Privacy's switch for the performance statistics, `statistics-2` or `off` (another word is read as `off`) | None | Changed by the switch | No |
| `usage-consent.txt` | The answer of the switch for the usage statistics, `usage` or `off` | None | Changed by the switch | No |
| `statistics-level.txt` | How much the performance statistics measure, and until when for Diagnostic | None | Changed in Settings > Privacy | No |
| `usage-statistics.txt` | The totals being added up, only while that switch is on | How often Open Record was used, never when | Starts again once sent; deleted when the switch is turned off | No |
| `statistics/` | The summaries not sent yet, 20 at most, and the last one written, only while their switch is on | The parts of the computer; the time each was written | Each goes once sent or after 14 days; all are deleted when the switch is turned off | No |
| `reports-sent.txt` | The time up to which crash logs were sent, or the time the reports were turned on | None | Changed by each report | No |
| `plugins/plugin-trust.json` | The signing keys the user trusts, and the address of a plugin registry | None, beyond the publishers' names written there | Written and removed by hand; Open Record only reads it | No |
| `plugins/plugins.json` | The plugins installed: version, on or off, what each may do; the number and checksum of the last registry list accepted | Which plugins the user installed | A plugin leaves it when it is uninstalled | No |
| `plugins/installed/` | The files of each installed plugin, and of the version before it | None of the user's | The plugin is uninstalled, or a later version replaces them | No |
| `plugins/data/` (one folder per plugin) | What each plugin keeps for itself | Whatever the plugin writes: Open Record does not know what it is | Deleted at uninstall only when the user ticks the box that says so; it stays otherwise | No |
| `plugins/staging/` | Copies of plugins shown to the user and not installed yet | None of the user's | Emptied at the next start | No |
| `plugins/marketplace/` | The last registry list accepted, and its signature | None | Replaced by the next one read | No |
| `plugins/marketplace-showcase/` | What the site last said of the plugins of Open Record's registry, and their pictures, 64 MiB at most | None | Replaced by the next one read; a picture no longer shown is removed then | No |
| `browser-sources.json` | Whether browser sources are on | None | Changed by the switch, or reset with the preferences | Yes, with the preferences |
| `<file>.tmp-<pid>-<n>` | A temporary file a crash left during a save | As the file it was replacing | Never read; not deleted, since another instance could still be writing it | No |

The settings archive (Settings > Advanced, ADR-0159) copies the files
marked "Yes" byte for byte, so whoever receives an archive can read the
window titles, paths, device names and channel names in it. It never
holds what the credential store keeps. It does hold the addresses of
browser sources, network streams and network sounds as they were typed,
and a private token in one with it; so does an exported scene file.

### The Windows registry

**Start with Windows**, off by default, writes the path of the program to the
value `Open Record` of the user's key
`Software\Microsoft\Windows\CurrentVersion\Run`, and turning it off removes
the value (ADR-0391).

### The operating system's credential store

| Secret | Name in the store | Kept until |
|---|---|---|
| Stream key of a destination | service `OpenRecord`, user `<profile>/destination-<id>/stream-key` | The destination is deleted, its key is cleared, or destinations are reset |
| SRT passphrase | `.../srt-passphrase` | As above |
| OAuth refresh token | `.../oauth-refresh-token` | As above, or the account is unlinked |
| The app's client identifier that token was given to, which is public | `.../oauth-client-id` | With the refresh token |
| The relay's stream key | the reserved destination 0 (`crates/application/src/services/live/relay.rs`) | The relay is forgotten |

On Windows the entries are generic credentials named `OpenRecord/<user>`
with local persistence, so they do not roam to other computers
(`crates/storage/src/credentials.rs`). OAuth access tokens are kept in
memory only.

### The recordings folder

The folder chosen on the Recording page; by default `Open Record` in the
user's Videos folder.

| File | Holds | Kept until |
|---|---|---|
| Recordings (`.mp4`, `.mkv`, `.mov`, `.webm`, split parts) | What was recorded | The user deletes them |
| `<recording>.orjournal` | The recovery journal: the recording's file name, a session number, byte and sample counts, checksums of the written fragments. No title, path or content. | Stays beside the recording after a clean stop; removed when the user discards the recording or it is repaired in place |
| `<recording>.ordismissed` | That the user dismissed an unrecoverable recording: its file name, sizes, times and a checksum | The user deletes it |
| Repaired copies (`.recovered.mp4`, here or in the folder chosen in Settings > Recovery) and remuxed copies (`.remuxed.mp4`) | Media | The user deletes them |
| Screenshots (PNG), stems (WAV), saved replays | Media | The user deletes them |
| `.openrecord-reserve-<pid>-<n>.tmp` | Free space held for a recording (no content) | Removed when released; a crash's leftover is removed at the next check |

### Elsewhere

| What | Where | Kept until |
|---|---|---|
| A downloaded installer | `%TEMP%\OpenRecord-update` | Deleted once it has run. One that was downloaded and not started stays until the next update, Windows' temporary file clean-up, the user, or its age once the user turned that on in Settings > Privacy (ADR-0344) removes it. `started.txt` there names the last installer started; no path or account |
| A browser source's profile (cookies, cache) | `%TEMP%\OpenRecord-browser-source`, one folder per page | The page or Open Record is closed; a crash's leftover is removed when the next page opens |
| Copies of the settings files being checked, while an archive is exported, checked or imported: channel names and any key pasted into a server URL, window titles, paths and device names, as in the files they copy | `%TEMP%\openrecord-settings-check-<pid>-<n>` (the system's temporary folder), with a `.lock` file beside it | The check ends; a crash's leftover is removed at the next start |
| The virtual camera's last frames | A shared memory section, while the camera runs | The camera stops |
| The camera's allowed users | `HKLM\SOFTWARE\OpenRecord\VirtualCamera` (`AllowedUsers`: account SIDs) | The camera component is removed |
| Replay buffer; chat history | Memory only | Open Record closes, or the buffer is emptied |
| The last moments of clips, not encrypted, only with Keep long clips on the disk (ADR-0404) | A file for each canvas in the folder shown on the Instant Delay page | The switch is turned off or Open Record quits; the next start after a crash |
| The delayed stream of Instant Delay | A file in the folder shown on the Instant Delay page, by default Open Record's cache folder | The delay stops |
| Logs | Standard output; a Windows release build has no console, so they are not shown. Their last lines, 96 KiB at most, are also in `runs/run-<ms>-<pid>.log` while the reports are allowed (ADR-0470) | The terminal that shows them is closed; the file is removed when Open Record quits, or by the next start |

Logs are written to hold no secret (the threat model, section 5.2, says
which tests check it). They can hold names the user typed (an audio
input's name), hardware names (the graphics adapter) and file names.
The errors of settings files and recovery name the file, not its folder
(see the threat model, section 5.11).

## What never leaves the computer

- recordings, screenshots, replays and stems, unless the user sends them;
- the settings and the settings folder's contents, unless the user
  exports an archive and shares it;
- the secrets in the credential store, except each stream key to its own
  server and OAuth tokens to their own platform;
- the camera, microphone, screen and application audio, except inside a
  stream the user started;
- logs and crash logs, unless the user turned the reports on.

## Removing everything

Uninstalling Open Record removes the program only. To remove the data
too:

1. In Settings > Advanced, reset every setting. At the next start the
   secrets of the destinations (stream keys, passphrases, tokens) are
   deleted from the credential store and each settings file is moved
   aside as a copy (ADR-0159). Deleting each destination also deletes
   its secrets; forgetting the relay deletes the relay's key.
2. Delete the settings folder, copies included.
3. Delete the recordings you no longer want, with their `.orjournal`
   files.
4. Remove the virtual camera from its page before uninstalling, if it
   was installed: this removes its registry keys and its DLL.
5. Turn off **Start with Windows** in Settings > Recording before
   uninstalling, if it is on.
6. Delete what is left of Open Record in the temporary folder: the
   `OpenRecord-update` and `OpenRecord-browser-source` folders, and any
   `openrecord-settings-check-` folder a crash left.

The uninstaller doing steps 1, 2, 4 and 5 itself is a gap listed in the
threat model (section 7).
