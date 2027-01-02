# Changelog

All notable changes to Open Record will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

Unreleased changes are tracked under the `[Unreleased]` section and are moved
into a versioned release section when a version is tagged. Dates use ISO-8601
(`YYYY-MM-DD`).

## [Unreleased]

### Added

- A start says where its time goes when `OPENRECORD_STARTUP_TRACE` is set,
  and `tools/memory/` reads what holds the memory of the running program:
  its regions by kind, its stacks, and, in a build made with
  `--features heap-sites`, the code each block of the heap was asked by
  (ADR-0478).
- What a copy for the Microsoft Store needs (ADR-0472): the same program in a
  package, without the virtual camera, updated by the Store, with reports and
  statistics as a choice. It is not in the Store yet.
- The interface in Brazilian Portuguese, Spanish, German and Russian, in
  **Settings > General > Language**, and by itself where the system's display
  language is one of them; the installer too. The chat's picker finds an emoji
  by its words in each language, with or without accents.
- **A silent recording is told.** When nothing is heard in the first 10 seconds
  of a recording or a stream, a notification says so once. Not while you muted
  the sound or paused the recording, and not after a first sound. Checked by
  automated tests.

### Changed

- A display shown in a preview and recorded at 60 frames a second is
  captured once, and what is recorded composes on the graphics device the
  previews share, instead of a second capture and a third device; the window
  keeps two buffers instead of three and a depth buffer of 16 bits
  (ADR-0475). On a GeForce RTX 3090 Ti a device is 8.4 MiB of video memory
  and the four buffers of a 1920×1080 capture 31.6 MiB; the figures of the
  application are in `docs/benchmarks/obs-2027-01-01-vram/`.
- `OPENRECORD_GPU_INVENTORY=<file>` writes, each second, the table of the
  textures and graphics devices alive, with the place that asked for each
  (ADR-0475).
- Stopping a recording no longer waits for periods it can be told the end
  of: the sound's last block is handed over when it is mixed, and the stop
  looks every millisecond whether its stages have ended (ADR-0479).
- An NVENC encoder keeps one spare output buffer instead of two: 3 MiB
  less memory for each open encoder at 1080p.
- A recording keeps less of its sound's waiting room in memory: each
  track or mix keeps its 2 s of room for a late reader, in a part that is
  only written while the reader is late (ADR-0484). Measured with no
  window, on recordings of 20 s: 1.3 MiB less working set with the one
  track a profile starts with (78.4 to 77.1 MiB), 4.8 MiB less with six
  tracks (96.3 to 91.5 MiB); private bytes and processor time unchanged.
- A recording no longer opens the mix only a stream carries (its reader,
  its AAC encoder and their thread): it opens with Go Live, ahead of the
  stream's first picture, or with an Instant Delay, and closes after them
  (ADR-0485).
- On Windows the window's thread rests while nothing of the window
  changes: it is no longer woken at each refresh of the display, nor by
  each picture of a preview the graphics card shows by itself (ADR-0486).
- On Windows the driver of the graphics card loads while the settings are
  read at the start, not after (ADR-0487).
- The thread that hands the mixed sound to the tracks allocates once for
  each block instead of twice. Measured with no window on a recording of
  one track, that thread takes 0.01 to 0.04 % of a core less (0.16 to
  0.19 % before, 0.14 to 0.16 % after).
- Recording or streaming a scene that is one source at its own size or
  larger, such as a display that fills the picture, takes less video
  memory: 191 MiB against 227 MiB at 1080p60 in ten runs on a GeForce RTX
  3090 Ti. The picture is converted for the encoder with no canvas in
  between, to the same bytes (ADR-0473). The preview of such a scene does
  the same.
- Closing Open Record while it records or streams asks first, on Windows, macOS
  and Linux: from the window, its keys, the icon near the clock and the Dock. It
  used to end both at once (ADR-0489). Checked by automated tests, not yet seen
  on screen by a person.
- On macOS, closing the window ends Open Record, as on the other systems: it
  stayed open with no window.
- On Windows the program preview is shown straight from the graphics card
  (ADR-0474): its pictures are no longer copied to the processor and back,
  and the window is no longer drawn again for each of them. The picture is
  the same, byte for byte, in automated tests on two graphics adapters.
  Fades and wipes, projectors, Linux and macOS show the preview as before.
  Not yet measured in ten runs, and not yet seen on screen by a person.
- The threads that draw the program and the previews wake once for each
  picture instead of twice when a picture is drawn in under two thirds of
  a millisecond at 60 pictures a second: the whole wait to the next
  picture is slept when the part a stop could interrupt would last under
  2 ms. Measured on the wait alone, with no window: 124 to 129 wake-ups a
  second before, 60 to 62 after.

### Fixed

- In French, the decimals of the mixer, the effects, the filters and the
  library come after a comma, as on the other pages.
- Two things grew with every recording over a long session and no longer
  do: a Windows handle now and then, because Media Foundation was shut down
  and started again each time (it now stays started, which keeps about 55
  handles and 4 MiB at rest after a first recording), and 18 KiB of memory
  in the audio encoders' list of streams.
- A source recording stopped by hand at the very moment the main recording
  started could be given up and never record with it. It now starts.
- On macOS, quitting during a recording or a stream finishes the file and ends
  the stream first. Not yet tried on a Mac.
- **Settings > Virtual camera** says in the language of the interface that the
  camera is not installed, or why it cannot be. It said it in English.
- The server of a destination may have an underscore in its name, as a local or
  a container network gives one (`rtmp://my_server/live`).

## [1.0.0-beta.1.1] - 2026-12-31

An addition to Beta 1, under the same name. All of it was checked by automated
tests, which pass on Windows, Linux and macOS, and by the lints. Little of it
was seen on screen by a person yet: each line says so where it matters.

### Added

**Scenes**

- **Motion**, a transition that moves the sources both scenes show from one
  place to the other, and a transition of its own for two given scenes
  (ADR-0463). Checked by automated tests, not yet seen on screen by a person.
- The animation of an item: keys of position, rotation, size and opacity, played
  when its scene starts or on demand (ADR-0463). Checked in the same way.
- A source can be placed again, in the same scene or another, on one canvas or
  both. Each place has its own opacity, the source is captured once for all of
  them, and removing one keeps the others (ADR-0458). Not seen on screen by a
  person.
- **Automation**: rules made of conditions and steps. They read the scenes, the
  sounds, the clock, the recording, the stream and which program is in front,
  and act on scenes, items, sounds, the recording and clips. A page edits them
  and shows their runs and their variables; they are kept with the settings and
  can be shared as files. After a safe start no rule is followed (ADR-0466).
  The watch of programs is written for Windows and has no automated test, and
  no rule was tried by a person.
- **Layers over all scenes**: up to 16 scenes shown over whichever scene is on,
  each with its switch, its transition, the scenes it leaves out, the canvases
  and the outputs (recording, stream) that show it (ADR-0464). Not seen on
  screen by a person.
- **Recordings of sources**: up to 8 more recordings at once, each of a canvas,
  a scene, a group or a source, started alone or with the main recording. Two
  that record the same picture share one encoder (ADR-0465). Measured on one
  NVIDIA card only.
- An import from OBS says what became of every source and filter: compatible,
  converted, partly, plugin needed or not supported, and offers the plugins the
  registry has for what is missing. It installs none by itself (ADR-0457).

**Sound**

- The patchbay shows where the sound ends: a **Recording** box and one box per
  stream channel. Wire a track to Recording and it is an audio track of the
  file; wire a track or a bus to a channel and the channel sends it, one sound
  per channel (ADR-0471). By pointer or keyboard. Checked by automated tests,
  not yet seen on screen by a person.
- **Several audio tracks**, a switch in Settings > Audio that shows the Record
  switch of each track and the default track. A routing with more than one
  track shows them without it (ADR-0471). Checked in the same way.

**Setup and reports**

- The Windows setup lets you choose the folder: a field and a Browse button on
  the page of choices, or `/DIR=` on the command line. The folder always ends
  with `Open Record`. A folder another account of the computer could change is
  refused, with what to choose instead (ADR-0469). Tested on a stand-in for the
  computer: no real installation in a chosen folder was made.
- When you allow crash reports, Open Record now reports native crashes, runs
  that ended without closing, an interface that stopped answering and starts in
  safe mode. Each report says what the app was doing, in fixed words, never a
  name, a title or a path (ADR-0470). Compiled for macOS and never run there.

**Plugins (host API 0.1.4)**

- A plugin can be an **effect on the graphics card**: shaders in WGSL and no
  program. Open Record checks and bounds the shaders, then runs them itself on
  the items of a scene, in every view, with settings for each item
  (ADR-0455, ADR-0467). An effect may ask for room around the picture, a picture
  of the user's, its own last result, actions with shortcuts, or a shader file
  of the user's that is read again when it changes. One that is too slow is
  turned off and says so. Run on Direct3D 11 in the tests; the engine for Linux
  and macOS is written and was not run for this list.
- An effect can say that it hides: while it cannot be drawn, its source is shown
  in no view. For effects people use to hide something.
- The settings a plugin lets the user set are real controls in the inspector:
  number, color, text, file, sound, choice, switch and picture, some shown only
  when another has a given value, with presets (ADR-0450, ADR-0468).
- A plugin can listen to a sound of the mixer and gets its levels, its bands
  and points of its wave (ADR-0459).
- A plugin can be told what the computer plays, with the picture of the album
  (ADR-0460). Tested with a stand-in for the system: no real player was tried.
- A plugin can be told the keys, the mouse and the gamepads while it is shown. A
  sign says so on screen, a shortcut hides them, and nothing is told of a
  password field (ADR-0461). Not tried with real keys by a person.
- A plugin can offer actions, which get shortcuts and buttons, and be told the
  scenes (ADR-0462).
- `openrecord-plugin-kit`, a small crate to write plugins in Rust without the
  host (ADR-0456). The Go kit and the scripts have the same messages.
- `or plugin new`, `check` and `pack` make effects too, from a WGSL template.

### Changed

- The consent of plugins that listen to a sound says what they are told: the
  level, the frequencies and the shape of the wave, up to 60 times a second,
  which is enough to rebuild a rough copy of the sound. It said that no
  recording was given, which was not exact (ADR-0459).
- A new profile has one audio track that holds every source, instead of six
  tracks with five empty ones. A routing you already saved is kept as it is.
  A profile that never changed its routing starts with one track too, and so
  records one audio track where it recorded six (ADR-0471). Checked by
  automated tests and by a recording with synthetic tones read back; not yet
  seen on screen by a person.
- Preferences are at version 39, for the **Several audio tracks** switch. An
  older version of Open Record cannot open them; files of older versions are
  read.
- Scene files are at version 22. An older version of Open Record cannot open
  them; files of older versions are read.
- Nothing looks for the viewers of a stream until a plugin that counts them
  runs. A thread woke every two seconds before.
- A scene that shows no effect of a plugin is no longer drawn again when an
  effect changes somewhere else, and a timeline that is hidden keeps no
  picture moving.
- The thread of an audio effect made by a plugin sleeps while its effect is
  bypassed, and the thread of a video filter ends when its plugin stops.
- The graphics card gets back what an effect held as soon as a scene is drawn
  without it.
- Less is done when nothing happens: the rules' thread ends when no rule is
  left to follow, the list of plugins is read from the disk only when a file
  changed, notifications are no longer looked for twice a second, and the PC
  preview stops while only the Mobile timeline is shown. Counted in tests, not
  measured as processor time.
- An effect must ask for the right to use the graphics card: one that does not
  is refused.

### Fixed

- The uninstaller no longer leaves its empty folder when an antivirus or Windows
  reads it at that moment.
- Without low latency, a stream or a recording made with the Windows software
  encoder lost most of its pictures: the encoder added B-frames nobody had asked
  for, whose times were refused. It is now told to make none (ADR-0237).
- A source that takes the sound of one application no longer ends Open Record.
- An effect taken off the list of accepted plugins is stopped, as other plugins
  are.
- A path you chose for a setting of a plugin is no longer told to the plugin
  when it offers that setting again as a text.
- A recording of a source set to start with the main recording starts again
  when the main one is started while its last file was still being finished,
  and it gets the layers of recordings, not those of the stream.
- Uninstalling no longer says it is done when it found nothing to remove, and a
  rule turned off because it looped stays off when that cannot be saved.
- More than 5000 transitions between pairs of scenes are refused with a
  message; those past 5000 were dropped without a word at the next start.
- Windows is no longer asked for the list of all programs each time the title
  of the window in front changes.

## [1.0.0-beta.1] - 2026-12-31

The first beta of version 1.0. The versions before it were used by several people on different
Windows computers, with GeForce RTX cards of the 30, 40 and 50 series and with
Intel graphics. What is new here was mostly checked by automated tests, and
partly by hand: each line says when something was not tried for real. A build
made just before this one was used for a live stream to Twitch and Kick at once.
Do not rely on it for a recording you cannot afford to lose.

Not verified: a recording or a stream with Intel's own encoder (on the Intel
computers that sent a report, the processor encoded), a capture card, a whole
recording on Windows 10, and a network that drops during a real stream. On Linux and macOS the app has only run on virtual
machines. Nothing is code-signed.

An older version cannot open the scenes, audio routing, settings and plugins
saved by this one. It leaves their files as they are, and updating again brings
them back.

### Added

**Plugins**

- Plugins can be written in JavaScript, TypeScript or Lua. A script runs on
  every system, in a sandbox and in a process of its own, with only what the
  user allowed. When it fails, the notification gives its error with the file
  and the line. Checked by automated tests on Windows; not run on Linux or macOS
  (ADR-0454).
- The `or` command makes plugins: `or plugin new` starts one from a template, in
  JavaScript, TypeScript, Lua, Go or Rust, `or plugin check` says what is wrong,
  `or plugin key` makes the key to sign with and `or plugin pack` the file users
  install. TypeScript needs no other tool.
- The Marketplace is a discovery page: one plugin across the top, rows for what
  is trending, new and updated and for each category, and a page for each plugin
  with its pictures, its text, its downloads and its permissions. **My plugins**
  shows those installed and those you added. Still nothing connects before you
  press **Refresh the list**; what it read stays on the computer (ADR-0453).
- Plugins can be written in Go with the kit in `sdk/go`; `templates/plugins/go`
  holds a widget, an audio effect and a video filter.
- **The Marketplace installs the plugins accepted on the site.** Their list is
  signed, each plugin shows its permissions before you download it, and its file
  comes from GitHub (ADR-0448). The first one is
  [Viewer counter](https://github.com/BuuDevOff/openrecord-viewer-counter).
- **Plugins nobody checked can be installed**, after a warning and a box to tick.
  They were refused until now.
- **Plugins that change the sound.** The effects of the mixer list the installed
  ones after Open Record's own, for a source, a bus or a track. An effect of a
  plugin adds 20 ms, and the sound goes on without it when the plugin is off or
  stops (ADR-0449). Checked by tests, not by ear.
- **Plugins as destinations.** An installed plugin can receive your live stream,
  as a channel without a stream key (ADR-0452). Checked by tests, not on a real
  stream.
- **Plugins that change the picture of a source** whose picture arrives in memory,
  such as a camera or an image. Displays and windows, which stay on the graphics
  card, are not filtered yet, and the inspector says so (ADR-0451). Checked by
  tests, not on screen.
- **Settings for each source of a plugin**, in the menu of the source, when the
  plugin offers some. One plugin can show different things in different places
  (ADR-0450).
- **Plugins can show how many people watch your streams**, if you allow it, on
  Twitch, YouTube and Kick with the linked account. They never get your
  accounts. Not confirmed on a real stream yet.
- **The `or` command.** `or plugin add` puts a plugin of GitHub, a folder or a file
  in the Marketplace, `or plugin delete` takes it out and `or plugin list` shows
  yours. The Windows installer puts the command on the PATH.

**Scenes and the Mobile canvas**

- **The Mobile canvas is arranged on its own.** The Sources panel has a list for
  the PC canvas and one for the Mobile canvas, each with its own order, groups,
  visibility and lock. **Add everywhere** adds a source to both, and the Add
  button of a list to that canvas only. A source can be put on the other canvas
  too, kept on one only, or removed from one (ADR-0419).
- The Mobile canvas of the preview is arranged by hand like the PC one: click,
  drag, resize, crop, turn, guides, safe areas, right click and keyboard. The
  first change gives it a list of its own and leaves the PC canvas as it was. The
  transform editor, Fit, Stretch and Center work on the canvas of the selected
  source.
- **Blurred background**, in the menu of a source: what it leaves empty of its
  canvas, above and below or at the sides, is filled with its own picture,
  enlarged and blurred (ADR-0446).
- **Fill the canvas** in the menu of a source. The handles of a source larger
  than its canvas stay inside it, so that a wide game can be resized by hand on
  the Mobile canvas.
- Delete on the preview removes the selected sources from their canvas, after a
  question.

**From another program**

- **Scenes of OBS Studio.** *Import collection…* and *Import scenes…* read a scene
  collection of OBS Studio: its scenes, groups, sources, their place and the
  usual filters. A scene of a vertical canvas goes on the Mobile canvas. The app
  names what was left out and what is to be chosen again (ADR-0425). The scenes
  of Streamlabs Desktop are read too, not tried on a real file.
- **Settings > Advanced > From another program** lists the scene collections of
  OBS Studio and Streamlabs found on the computer, and the profiles of OBS
  Studio. A profile brings its recording format, video bitrate, picture size,
  frame rate, replay length and stream delay, after showing what would change.
  Its stream key is never read (ADR-0428).
- **Clips from Medal**, in the same section, copies your clips into the Library
  and leaves the originals where they are. Not tried with a real Medal folder.

**Streaming and sound**

- **A delay for one channel, from Production.** The Instant Delay button opens a
  panel instead of a menu, where you choose the delay for all your channels or
  for one of them, before you go live and while you stream. The other channels go
  on as they were. The panel has a field in seconds, a slider with more room for
  short delays, and Off, 15 s, 30 s, 60 s and 300 s; your presets, the marks and
  the ways to finish are under **More** (ADR-0420). A different delay for each
  channel was not tried on a platform.
- **An emoji picker in the chat.** Search in French or English, categories, the
  ones you just used, and the emotes seen in the chat (ADR-0444).
- **Stop listening.** The mixer always says who you hear and on which device, and
  one press stops it all (ADR-0427).
- A source is added from the mixer, and each strip names its device: change it,
  mute it or remove it there. An unplugged device says so on its strip and offers
  the others.

**Around the app**

- **Performance statistics tell two more things**, only if you turned them on: how
  far the computer's sound is from the picture (ADR-0437), and why the graphics
  card did not encode when the processor did (ADR-0436).
- The virtual camera component says its name and version in Windows (ADR-0434).

### Changed

- **Recordings are in AV1 by default on an NVIDIA card that encodes it, GeForce RTX
  40 or later.** This includes anyone who never chose a recording codec, or had
  left it the same as the stream. While a stream or the clips run, the recording
  shares their H.264 encoder as before. Some video editors and older players do
  not read AV1: **Settings > Recording > Recording codec** > *Same as the stream*
  goes back to H.264 (ADR-0435). This choice was not tried on such a card yet.
- Recordings go in the `Record` folder of your recordings folder, clips in
  `Replay` and pictures in `Screenshot`. Files made before stay where they are
  and are still listed (ADR-0421).
- The `.orjournal` file next to a recording is removed once the recording is
  finished without a problem. It stays when one was cut short (ADR-0423).
- **The chat panel is redrawn.** The filters are behind one button, messages show
  the author and the platform at a glance, those one person writes in a row are
  grouped, and the message, its channels and its buttons are one card. A press on a
  name writes to that person (ADR-0444).
- Hearing a source is one headphones button on its strip: press to hear it, press
  again to stop. Whether the stream has it too is in the button's menu. It
  replaces Mon, Only and Mon+ (ADR-0427).
- **The patchbay is redrawn**, with boxes that say what they are. It lights the
  whole way of the sound under the pointer and says it in words. Two clicks, or
  Enter and the arrows, join two boxes or part them; Shift with the arrows moves
  the view, and buttons add, find, tidy up, fit and zoom (ADR-0427).
- Settings > Audio has no Devices card any more: each source shows its own device,
  buffer and delay, what you listen on is under **Listening**, and the stream mix
  and the channels share a card.
- On Windows, the virtual camera is in the list of other applications as soon as
  Open Record has opened once with its component installed, and no longer only
  after you turned it on: a program opened before you turn it on finds it. Until
  then it shows the Open Record picture (ADR-0426). Checked by automated tests,
  not yet with other programs.
- **Less memory and graphics memory.** On Windows, a captured display is drawn
  from the picture Windows gives instead of a copy of it (ADR-0439), and the
  encoder's graphics device lives only while something is recorded or streamed;
  the first recording after a rest starts about 25 ms later (ADR-0440). The
  graphics driver is asked for the memory it keeps of textures that are gone
  (ADR-0441). Fades, filters, previews, NVENC, clips and Instant Delay give back
  the memory they no longer need, and saving a clip no longer copies the whole
  buffer.
- **Less work for the processor and the graphics card.** A scene where nothing
  moves is composed once a second instead of on every frame, and its preview
  sleeps until a new picture comes; the recording, the stream and the virtual
  camera still get every frame (ADR-0429, ADR-0443). A new picture of the preview
  redraws the preview only (ADR-0438). Silent audio tracks, mono microphones,
  covered panels, windows not in focus, recording to MKV and streaming over RTMPS
  cost less. Software encoders no longer hold the graphics card while a picture is
  read.
- On Windows, the graphics card decodes the video files of a scene when it can,
  which takes much less of the processor (ADR-0432). Pictures of a video file
  reuse their memory: converting one of 1080p takes 3.2 ms instead of 4.5 ms
  (Ryzen 7 7800X3D, one short run). An image shown in several views is loaded once.
- **The Performance panel says three decimals** for percentages, memory, times and
  rates. Its p50, p95 and p99 are computed on the last 512 times measured, and no
  longer rounded to fixed steps (ADR-0445). The Stats panel shows the encode time
  of a recording in AV1 or VP9 while it runs.
- Background shortcuts act at once instead of at the next look of a timer.
- Return to live, the delay shortcuts and a delay chosen for all the channels no
  longer stop at separate delays: they replace them. The Instant Delay button and
  its panel say "1 min 30 s" instead of "90 s".
- Plugins, their data, the marketplace's list and the publishers you trust are
  in one `plugins` folder, which **Open plugins folder** opens (ADR-0422).
- On Linux, AAC sound comes from the FFmpeg installed on the computer; Open
  Record no longer ships an encoder of its own. Without FFmpeg, recordings take
  Opus, and RTMP and SRT streams are refused with what to do (ADR-0424).

### Fixed

- Recordings and streams keep pictures that were composed and then replaced by
  the next one when the computer was a little late, which made a video less
  smooth, above all at 60 pictures a second or more (ADR-0418).
- A finished MP4 recording or replay shows its length in Windows' player. It
  was shown as a live video, without its length (ADR-0433).
- A scene chosen to fill a delay is shown whole, as you arranged it, on a stream
  of another size than 1920 × 1080 or 1080 × 1920.
- A chat widget with a place of its own on the Mobile canvas is drawn at the size
  of that place in the previews of that canvas, as in recordings and streams.
- An RTMP or RTMPS server address without a path, such as `rtmp://host`, is
  refused when it is saved. It was accepted, and failed when going live.
- Extracted copies on Linux update themselves: they only opened the download page
  until now. A copy of 0.9.0-alpha.4 or earlier needs one last download by hand.
- The setup's window stays in front while it installs, after Windows asked for
  permission. So does Open Record's when it installs the camera.

## [0.9.0-alpha.4] - 2026-12-28

The fourth alpha, and the first one that captures, records and plays on Linux
and macOS. Do not rely on it for a recording you cannot afford to lose. Parts of
it were tried on one Windows 11 computer (NVIDIA RTX 3090 Ti) while they were
being made; this exact version has only been run by automated tests and on
GitHub's machines. On Linux and macOS it has only run on virtual machines, never
on a computer someone uses. Nothing is code-signed.

Two fixes below come from error reports and could not be reproduced on the
computers that sent them: the end of a channel's delay on a busy disk, whose
cause is the probable one, and the message about Windows' controlled folder
access.

### Added

- Right-click **Replay** or **Clips** in Production to set how long a clip is,
  from 15 seconds to 20 minutes, without opening Settings. A longer clip gets
  the memory it needs.
- **Linux and macOS: the app captures, records and plays.** What ran, and
  where, is in the [support matrix](docs/testing/support-matrix.md); none of it
  has run on a Linux desktop or a Mac someone uses.
  - Capture of displays, windows and regions: X11, Wayland through the
    desktop's portal and PipeWire, and macOS 13 or later. Cameras and capture
    cards too.
  - The sound of the computer, microphones, one application alone, and
    listening to the mix: PipeWire or PulseAudio on Linux, Core Audio on macOS.
    The computer's sound needs macOS 14.4.
  - H.264 and HEVC: NVENC (driver 570 or newer) and VA-API on Linux,
    VideoToolbox on macOS. Without them, AV1 on the processor at a small size.
    AAC sound on both.
  - Scenes, transitions and previews on the graphics card (Vulkan, Metal), or
    on the processor.
  - Video files, sound files and videos over HTTP or HTTPS. On Linux, H.264 and
    HEVC files need a graphics card that decodes them: through VA-API, or with
    NVIDIA's own driver.
  - Web pages as sources: with an installed Chromium, Chrome, Edge, Brave or
    Vivaldi on Linux, with the system's WebKit on macOS.
  - Global shortcuts, notifications, the trash, staying awake while recording,
    and one Open Record at a time. Linux says when no Secret Service can keep
    stream keys. An unpacked copy updates itself on Linux; on macOS the new
    version's disk image is downloaded, checked and opened.
- Clipping can start when a game starts and stop when it closes (off by
  default), on Windows.
- Clips are named and sorted by game, with a list you can correct and a folder
  per game if wanted. The Library shows them by game, with favourites.
- Clips of the PC canvas, the Mobile canvas or both, and a key for each of
  several lengths.
- Long clips can wait on the disk instead of in memory. If the disk refuses,
  they stay in memory and the app says why.
- A limit on the space clips take. It warns first, moves clips to the Recycle
  Bin and never removes favourites (off by default).
- **Performance mode** on the Instant Delay page. On, the file of the delay and
  of clips kept on the disk is written straight to the disk and leaves the
  system cache free, as before. Off, it goes through the cache: quicker, and the
  cache can grow by the size of the file. Recordings do not change.
- Library: save a part of a video from a keyframe without encoding it again, or
  **Save the exact part**, which encodes only the few pictures the cut needs.
  The original is kept.
- Library: **Vertical version** makes a 9:16 copy of a video, framed with the
  mouse or the keyboard.
- Windows: an icon near the clock, clips with the window closed, and start with
  Windows (off by default).

### Changed

- Studio mode and the transition are in the header of the preview, which takes
  the room of the row they had above it. The transition's settings open over the
  canvases, and in studio mode the commands are in one row under the Preview and
  the Program. The Program shows both canvases in one panel, and the switches of
  the previews say which canvas they are for.
- A canvas that is captured several times opens one capture of a display.
- Go Live and Record need a scene: without one, their buttons are off and say
  to add a scene first. Record used to record the display.
- End Live asks before it ends the stream. With Instant Delay, the stream then
  ends once viewers have seen what waits, the button counting down. Pressing it
  again offers to cut at once.
- A scene without a source is black, in a recording and in a stream, instead of
  showing the primary display.
- The virtual camera shows the Open Record logo while there is no picture yet,
  instead of a grey bar.
- Error reports hold only what Open Record got wrong. A disk that is almost
  full, a folder that is not there or a device unplugged is said on screen, as
  before, and no longer sends a report.
- On Windows, the virtual camera stays in the list of other applications once it
  was started, even with Open Record closed. They then see that logo. Removing
  the camera component in Settings takes it out of the list.

### Fixed

- An application that opens the virtual camera no longer sees the last picture
  of its previous use first.
- On macOS, a recording or a stream shows the screen again once the display
  that was turned off wakes, instead of staying black.
- The preview no longer loses the reason why a source is not drawn when it
  finds it as it starts.
- A result of the search of the Settings opens at its section also the first
  time its page is shown.
- The choice that keeps clips ready is at the top of Settings > Recording >
  Saved clips, with the other choices of the clips.
- The Screenshots tab of the Library is empty before the first recording,
  instead of showing an error, and no error report is made of it.
- On Linux, the preview stops while the session is locked or the screen saver
  covers the screen.
- A screenshot has the size of the PC canvas, 1920 x 1080, instead of the size
  the preview has in the window.
- The search of the Settings finds the saved clips, the video encoder, your
  destinations, the audio outputs, the listening device and unfinished
  recordings.
- The picture no longer stands still when drawing a scene takes longer than a
  frame.
- The preview no longer slows down after one long drawing.
- No sound device is opened before the first page is answered.
- A window protected by its program says so instead of staying black without a
  word.
- With several audio tracks, a disk busy for less than a second could end the
  delay of a channel. It now has 2.5 seconds, with up to seven tracks.
- When Windows' controlled folder access keeps Open Record out of the
  recordings folder, the app says so and what to do, instead of saying that the
  folder could not be made.
- The warning that disk space is low no longer comes and goes while recording.
- The names of the inputs can be read in the audio mixer.
- Recordings made with an AMD graphics card failed and left no file. They are
  whole now: tried on an AMD Radeon integrated GPU, in H.264.
- A recording made by the software AV1 encoder kept too little detail to read
  text.

## [0.8.3-alpha.3] - 2026-12-28

The third alpha again, with a new number so that every earlier version can
update to it. Like the one before, it was run on one computer (Windows 11,
NVIDIA RTX 3090 Ti) and much of it was only tested by programs: do not rely on
it for a recording you cannot afford to lose. Nothing is code-signed. Version
0.1.0-alpha.2 cannot read the settings this one saves.

Real streams to YouTube, Twitch and Kick were tried with the version before and
work, and so does the Instant Delay on YouTube.

### Added

- Files for Linux (x86-64) and macOS (Apple silicon), to try the interface. The
  app cannot capture or record there yet, and nobody has run these files on a
  real computer.

### Changed

- Usage statistics are sent as you use the app, once a minute at most, instead
  of once a week. The question is asked again: a yes to one report a week is
  not a yes to this.

### Fixed

- First steps: a platform you have signed in to shows a grey "Connected"
  instead of still offering Connect.
- Opening the Library before the first recording no longer counts as an error,
  nor sends a report.
- Opening the Instant Delay settings before its first use no longer counts as
  an error, nor sends a report.

## [0.1.0-alpha.3] - 2026-12-27

The third version for testers, on Windows, and the first one called an alpha.
It was run on one computer (Windows 11, NVIDIA RTX 3090 Ti) and much of it was
only tested by programs: do not rely on it for a recording you cannot afford to
lose. Nothing is code-signed. Version 0.1.0-alpha.2 cannot read the settings
this one saves.

### Added

- A new Windows installer, in the style of the app. It installs for everyone on
  the computer, asks Windows for permission once, and sets up the virtual camera
  too, unless you turn it off. It opens on the terms of use. Uninstalling keeps
  your settings and recordings.
- First steps, once when Open Record opens: pick your theme, take a short tour
  of the studio and add your channels. You can skip any of it, and see it again
  from Settings > General.
- Updates look like the installer. The dialog shows how far the download is, and
  says why when an update does not start; you can hide it, and the update goes on.
- The page your browser shows after signing in to a channel has the look of the
  website, in English or French.
- On Windows 11, the window has rounded corners when it is not maximized.
- Add your Twitch, YouTube or Kick channel by signing in, in Settings >
  Accounts: the server and stream key come with it. On YouTube, Go Live opens
  the broadcast. Signing in needs openrecord.studio to be reachable: it names
  the app to the platform and keeps nothing. Google has not verified the app
  yet: it may accept only the accounts of its testers, and ask them to sign in
  again every 7 days. A YouTube stream key works for everyone.
  TikTok and Instagram give no key to other apps: their row opens the page
  where it is.
- Clips while you play: **Keep clips ready** in Settings > Recording keeps the
  last moments of the scene with no recording and no stream. A dot on the
  Replay button shows that it is on. It needs an H.264 encoder on the graphics
  card, and is off until you turn it on.
- **Crash and error reports, performance statistics and usage statistics.**
  Nothing is sent before you say yes: Open Record asks when it first opens,
  with a Yes and a No, and Settings > Privacy has a switch for each. Alpha and
  beta versions need them: without your yes, the app stays closed. They never
  hold what you record, a key, a name or a file name;
  [what they hold](docs/telemetry.md) is listed field by
  field.
- A Save clip shortcut, F8, which also works while a game is in front. If F8
  was already yours, it keeps what you gave it.
- Clips show the full-screen game in front instead of the scene. Recordings and
  streams always show the scene. A switch in Settings turns this off.
- The audio tracks a clip holds can be chosen in Settings > Recording.
- Shift+F8, Ctrl+F8 and Alt+F8 save the last 15, 30 and 60 seconds. The
  lengths can be changed.
- A small notice over the game and a short sound say whether a clip was saved.
  Each has a switch, and both stay silent while you record or stream. The
  notice slides in with the logo and leaves after 2.5 seconds.
- A **Clips** switch in the Production bar, in windows at least 1440 px wide.
- A clip that could not be saved is told outside the window too.
- Record and Go Live no longer empty the seconds kept for clips, unless the
  canvas, encoder or audio track settings changed since.
- In the patchbay, a link can read a strip before its effects, to record your
  voice untouched while the stream hears it processed. Two boxes can be joined
  by one link per point.
- Settings > Recovery: a folder for repaired copies and the size of the space
  held on the drive while recording.
- Settings > Privacy: the crash logs kept on this computer, and removing old
  logs and update installers by age. Off until you turn it on.
- **Read the formats again** in the menu of a camera.

### Changed

- Open Record is now an alpha, no longer a pre-alpha.
- Settings > Privacy is shorter: three switches, and a link to the website for
  the rest.
- Previews and projectors are no longer held to 30 pictures a second: each
  runs at the frame rate its canvas is recorded at, up to what the display
  its window is on can show, and follows a change of either at once.
- Settings are redrawn: an icon for each page, pages in four groups, one kind
  of row for every setting and shorter texts. The selection and the pages glide
  into place, unless motion is reduced.
- A portable copy now installs an update by itself after you say Yes, instead
  of opening the download page.
- The Library tab shows its files as a grid, with a search by name and
  drop-downs for the order, the state and the date. The player opens beside the
  grid when a file is chosen, and closes with Escape. A video plays without
  sound on its card while the pointer rests there.
- The settings file is in version 34: version 0.1.0-alpha.2 cannot read it.

### Fixed

- The installer asks you to close every open copy of Open Record. An older one,
  opened from another folder, used to come forward in place of the new version.
- Looking for an update works when GitHub refuses with "http status: 403",
  because too many programs on the same internet connection asked it.
- In a small window, the buttons of the Production bar no longer move away from
  the pointer after a clip was saved, and the bar no longer runs out of the window.
- An encoder that refused a setting is tried again once the setting changes,
  instead of after a restart.
- The sound of Matroska videos with AAC is no longer 21 to 23 ms late.
- A video whose loop is switched off near its end no longer plays once more.
- An alert no longer goes on in the widget of another scene collection.
- When the recordings folder is missing, or its drive is away, the Library
  says so.
- Settings from a newer version, or that could not be opened, are told in a
  notice.
- Previews no longer drop to about 6 pictures a second with a graphics
  driver that does not say when a picture is finished.
- With an Instant Delay, a replay shown while the delay grew could contain
  images captured before Go Live, when the replay buffer already held some.

## [0.1.0-alpha.2] - 2026-12-25

The second version for testers, on Windows. As before, it was run on one
computer (Windows 11, NVIDIA RTX 3090 Ti) and much of it was only tested
by programs: do not rely on it for a recording you cannot afford to lose.
No live platform has received a stream from it yet, no microphone was
tried, and listening on several headsets was tested with fake devices
only. Nothing is code-signed. Version 0.1.0-alpha.1 cannot read the
settings this one saves.

Open Record is now open source, under the MIT License, which replaces the
Open Record License 1.0: selling it is no longer forbidden. Everyone who
wrote a part of it still owns that part.

### Added

- When Open Record starts and a newer version is out, it asks whether to
  install it. Yes downloads and checks it, installs it and opens the new
  version; No keeps the version you have until the next start. A portable
  copy opens the download page instead. The question can be turned off in
  Settings > Updates, with the check at startup.
- A Devices button in the mixer: add, change and remove the devices sound
  comes from, the headsets you listen on and the outputs the mix plays on.
- Monitoring plays on up to four devices at once, such as two headsets.
  Tested with fake devices only.
- A sound source can be given another device and keeps its strip, its
  routes and its effects.
- Recording in AV1 on graphics cards that encode it (GeForce RTX 40 and
  later), chosen in Settings > Recording. Never run on such a card.
- A Library tab between Production and Settings, with the recordings, the
  replays and the screenshots Open Record made, and no other file. Videos
  play in the app, with their sound on the default listening device, and
  screenshots open in a viewer that zooms. Playing needs Windows, and its
  AV1 or VP9 extension for those formats.

### Changed

- Settings use the width of the window: panels in columns, lists for
  devices, and nothing drawn outside its frame.
- The previews and the captures they show stay on one device of the
  graphics card instead of going through memory. In a test with three
  previews of a 3440×1440 display they take 2.4 ms a picture instead of
  20.9, 10 % of a processor core instead of 59, and 80 MiB of physical
  memory instead of 202. Record and Go Live are drawn as before.
- Less processor time: at rest 5.8 % of a core instead of 9.5, and while
  recording 1080p60 9.2 % instead of 15.1, over 2 and 3 short runs.
- The performance panel shows the memory in use next to the memory
  reserved, and says which engine of the graphics card is the busy one:
  while recording it is mostly the video encoder.
- The memory the graphics driver takes for a recording is given back once
  nothing records: 75 MiB stay instead of 255 in a test without a window.
- The replay buffer takes the memory of what it holds instead of filling
  its limit.
- The Library plays videos on the graphics card: a 1080p60 recording plays
  at its 60 pictures a second instead of 22, for 34 % of a processor core
  instead of 136. HDR videos are still decoded by the processor.
- Pictures of cameras and videos are converted about twice as fast.

### Fixed

- Ending a delayed stream with Finish stops at the press on every channel.
  On a busy computer a channel could play a picture or two captured just
  after it, once the delay had passed.
- A recording of a 60 Hz display no longer repeats pictures it should have
  replaced: 1 or 2 in 48 seconds instead of 23 to 28, for about 26 MiB more
  of video memory.
- Closing a camera no longer leaves a thread and its pictures behind when
  the camera has stopped answering. Not tried on a real camera.
- A camera that was busy or failed to open is tried again by itself every
  ten seconds, without Reconnect.
- The player shows the length of recordings that do not say it themselves.

## [0.1.0-alpha.1] - 2026-12-24

The first version to install, for testers, on Windows. The app has been
run on one computer (Windows 11, NVIDIA RTX 3090 Ti) and much of it was
only tested by programs, not by hand: do not rely on it for a recording
you cannot afford to lose. No live platform has received a stream from it
yet, and no webcam or microphone was tried. On Linux and macOS it opens no
capture, audio device or recording. Nothing is code-signed.

Open Record is now under the Open Record License 1.0, which replaces the
draft: the MIT license with one more condition, do not resell Open Record.
Parts of the code may go into other products, paid ones included, and
everyone who wrote a part of it owns that part.

### Added

- Recordings can be in VP9, in MKV or WebM, where Windows has an encoder
  for it: Settings > Recording offers it under the recording format. The
  picture is 1280×720 at 30 fps at most. Such a recording does not fill
  the replay buffer and is not converted to classic MP4; streams keep
  their codec.
- Settings > Advanced chooses the graphics card that draws and encodes,
  on a computer with several, and how many threads a software encoder may
  use. A card that is gone gives way to the automatic one, and Record
  says so. Not tried on a computer with two cards.
- Settings > Video chooses the colour of each canvas (Rec. 709 or 601, in
  limited or full range), and says when the canvases need much of the
  free memory in the software encoder.
- Instant Delay can keep chosen inputs and buses live past the delay, for
  the channels you pick, after a question that names what viewers would
  hear at once. Its page also says whether a lower delay is reached little
  by little, and whether a channel fills or stops when its delayed content
  cannot be used.
- Emergency protection holds every channel back from the moment it is
  asked until a delay is set or you return to live, and ends a stream that
  was playing out what it held.
- A plugin can be an input of the audio routing: Settings > Audio offers
  the installed plugins that make sound, WebAssembly ones included, and
  says how often one was late.
- A plugin can be installed from one `.orplugin` file. Settings > Plugins
  and the Marketplace say which plugins have an update and which the
  registry withdrew, and look again when you ask.
- Settings > Hotkeys also changes the shortcuts of the scenes rail and of
  the preview, and lists one to show each of the first nine scenes, in the
  background too; those have no key until you give one.
- The menu of an item copies it, with the selection it is in, and its
  filters: they are pasted into another scene, or onto another source.
- A source just added asks at once what it shows, and an import names the
  sources whose files are not on this computer.
- Notifications say when a recording stopped on its own and why, when the
  device of an input is missing during a recording or a stream and when its
  sound is back, when a stream started without sound, and when the software
  encoder does not keep up.
- A channel that failed says why and what to do under its row, and so does
  a Retry that is refused.
- At startup, a settings, channels or routing file that could not be read
  is named, with what to set again; the old file is kept. A recordings
  folder you chose that is not there is said too.
- Settings > Instant Delay names each channel that a delay takes off the
  canvas it asks for, and exporting the settings warns that the file holds
  the addresses of web pages and network sources as they were typed.
- The chat says when a sign-in stopped working and why a chat dropped,
  offers Try again, and keeps the messages you scrolled back to in place
  while new ones arrive.
- The chat and alert widgets have an inner margin, wrap long messages, and
  their menus say which platform gives which alert.
- A window that this version of Windows does not allow to be captured says
  so.
- The bell and the window buttons have tooltips.

- Instant Delay can be changed while the stream runs: raise it, skip or
  catch up, return to live, finish what waits, or stop and keep it as a
  file. Each channel can have a delay of its own, and Competitive
  Protection holds public channels to a minimum you set. Settings >
  Instant Delay also chooses where the stream waits (disk, memory or
  both) and within what limits, what plays meanwhile (the last moments, a
  clip, a scene or chosen replays), and a shortcut for each preset; the
  Cinematic profile adds a REPLAY sign, slow motion and a faster
  catch-up. Not tried on a real platform.
- Go Live over SRT, with a latency, a stream ID and a passphrase, and
  over WHIP, with a token. Tried against servers on the same computer
  only.
- Record and Go Live compose the active scene and encode H.264 without
  an NVIDIA card too: with the AMD, Intel or other card's encoder through
  Media Foundation, then Windows' own, then software AV1 at a smaller
  size. Settings > Output names the encoder used and why the others are
  not. No AMD or Intel encoder has been tried yet.
- A channel that asks for another codec, bitrate, frame rate or sound
  than the others gets an encoder of its own.
- Settings > Audio adds microphones, other devices, single applications
  and a WAV sound served on the network, delays or removes each, sets
  each device's buffer size, chooses the VOD track and the mix of each
  channel, and the codec of each recorded track: AAC, Opus, FLAC or PCM.
  WebM recordings can have sound, in Opus.
- The patchbay has sidechain and conditional nodes, and plays a bus on a
  device of its own.
- The sound of video files and playlists is heard, recorded and streamed
  in time with the picture. Audio file sources take the formats Windows
  decodes, and an item's menu says why a file is not heard.
- New sources: the full-screen game in front, a web page drawn by the
  system's WebView2 in a process of its own, with a switch that turns all
  of them off, a video read over http or https (without its sound), and
  the pictures or text of a plugin.
- HDR displays, HDR video files and HDR capture card modes are brought
  down to SDR instead of looking burnt or washed out. No HDR display has
  been tried yet.
- Items can be mirrored, made transparent and scaled with a filter of
  their own (nearest, bilinear, bicubic or area).
- Studio mode has Transition settings: cut, fade, wipe with its
  direction, or a stinger from a folder, for each canvas. The Mobile
  canvas has its Preview and Program in the stage, and each preview can
  be turned off.
- Projectors: the Preview, the Program or one scene fullscreen on a
  display you pick, from the canvas and scene menus.
- Chat and alert widgets are drawn in the previews, recordings, streams
  and virtual camera, can be animated and placed for a tall canvas, and
  alerts come from Twitch and YouTube chats.
- Chat: with a connected account, messages can be written to Twitch,
  YouTube and Kick, and YouTube's chat is read. Emote pictures and
  avatars are loaded once you turn them on. Kick's chat cannot be read by
  a desktop app.
- Titles and categories are set on Twitch, YouTube, Kick and X at Go Live
  once the account is connected, and Settings says what each platform
  allows on streaming elsewhere at the same time, with its page.
- Settings > Destinations sets the upload speed checked before Go Live
  and an optional relay, and warns that plain RTMP sends the stream key
  in clear.
- Settings > Plugins installs a plugin from its files, updates it, goes
  back to the version before and uninstalls it, asking first. The
  Marketplace tab browses a signed registry you name; Open Record runs
  none. WebAssembly plugins run in a sandbox. Templates and a packaging
  tool come with the source.
- The scenes, channels, mixer, chat, Performance panel and recordings
  library can each open in a window of their own.
- One Open Record runs at a time: a second start brings the open window
  forward.
- Every page, and the reasons the app gives, are in French when French is
  chosen.
- The computer stays awake while recording or live.
- The transport bar shows the frames lost and the encoder's load, and a
  recording or a stream says what it lost.
- Each release carries a bill of materials and a signed statement of
  where its files were built. No release has been published yet.

- Instant Delay: Settings has an Instant Delay page (the delay in
  seconds or MM:SS from 0 to 20:00, a slider, the user's presets, and
  the folder of the delay file with its free space). A delay saved there
  delays every channel from the next Go Live: the stream is kept in a
  file in that folder for as long as it runs, Go Live refuses in words
  before connecting when the disk cannot hold it, and a file left by a
  crash is removed at the next start. Each channel is held behind a
  leak guard: a fault suspends the channel rather than send anything
  early or go back to live. A quick control beside Go Live says the
  delay's state in words and offers the presets, Return to live and
  Emergency protection, with shortcuts on the Hotkeys page that may
  work in the background.
- Settings > Plugins lists the installed plugins and turns one on after
  a permission prompt; plugins turned on start at the next launch, never
  in safe mode. Plugin packages are signed folders checked against a
  trust store; four example plugins and a plugin SDK guide come with the
  source.
- Settings > Accounts connects an account to each saved destination of a
  platform set up for sign-in: Connect opens the platform's sign-in page
  in the browser, and Refresh and Disconnect check or revoke the link
  (ADR-0253). No platform is set up in a default install.
- Settings > Advanced has a Settings backup section: export the settings
  to one file, import one, or reset them; import and reset take effect
  at the next start, and each file replaced is kept beside it as a copy
  (ADR-0159).
- The chat drawer in Production shows Chat Global: once it is opened it
  joins the chats of the enabled Twitch destinations, with platform chips, filters by text, user and links, and times in the
  system's time zone. It can stay pinned above the dock.
- Chat widget and alert widget sources, saved with the scene and edited
  from the item's menu (fonts, colours, opacity, background, spacing,
  badges, how long a message stays, filters), with test alerts from the
  alert widget's menu.
- Cameras and capture cards are shown in the previews, Record, Go Live
  and the virtual camera, one capture per device shared by every view.
  Not tried with a real device yet.
- Media playlist and audio file sources: a playlist plays its videos in
  order, and an audio file is heard through the audio routing while its
  scene is on air.
- The item menu opens a transform editor with position, size, rotation
  and crop as numbers, and several selected items move, align and
  spread together in one undo step.
- Reconnect reopens a lost source in the preview and in recordings and
  streams; the preview plays video files and folder slideshows; a
  display source's region is captured alone in the preview, Record and
  Go Live.
- Studio mode: edits in the Preview stay off the Program until the next
  Transition, studio mode is kept between runs, and recordings' names,
  the virtual camera, Record and Go Live follow the Program.
- While an input is monitored, the Monitor bus plays on the monitoring
  device chosen on Settings > Audio, and a source that would feed it
  back is muted there.
- Settings > Output sets the video encoder: rate control, bitrate and
  peak, quality, keyframe interval, B-frames, low latency and preset, as
  the encoder in use offers them. Record and Go Live open the encoder
  with them; rav1e now takes a constant bitrate.
- Recordings can be MP4 or MOV: they are written crash-safe and finished
  in place at the stop, and recovery repairs them when cut. Recordings
  and saved replays carry the time they started. An MKV recording can
  hold FLAC and PCM tracks.
- The recordings library sorts by date, name, size or length, shows
  finished recordings, repaired copies, those that need a look or those
  being recorded, and lists repaired copies with their size and
  duration.
- The replay save, conversions, stem exports and the later parts of a
  split recording are watched for free space like the recording, and a
  recording stopped for low space says so in a notification.
- Every enabled canvas of Settings > Video gets a pipeline of its own,
  sharing the captures, and each destination streams the canvas its
  Stream section chooses.
- Record while live shares the stream's encoder when its settings allow
  and runs its own otherwise, saying which; a recording that stalls is
  cut off without costing the stream a frame.
- A channel's switch stops or starts that channel alone while live.
- Windows notifications tell of a saved replay, a finished conversion,
  a dropped channel and a low-space stop while the window is not in
  front, with a switch to turn them off; Record and the studio commands
  can be set to work while Open Record is in the background. Tooltips
  and menus name the keys the user bound.
- Crash logs: each crash leaves a log with keys, paths and quoted names
  removed, the newest ten kept and never sent. After two starts that did
  not finish, or with `--safe-mode`, Open Record starts without the
  saved scenes, layout, routing and plugins and says so above every tab.
  Settings > Privacy has a telemetry switch, off by default; nothing is
  sent either way.
- An adaptive resource policy, off by default, in Settings > Advanced:
  under load it lowers the preview first, then the stream's bitrate down
  to a floor, never while a recording shares the stream's encoder unless
  the user allowed it, and says each step.
- The Performance panel shows render and encode latency, frames lost by
  stage, upload and audio underruns.
- Settings has a search field that finds pages, sections and settings,
  and a page whose service this build lacks says so under its title.
- Settings > Recovery has its controls, among them whether the
  recordings folder is checked at start.
- Screen readers hear the name, role and value of every control.
- Open Record follows the Windows high contrast setting: each theme
  becomes opaque, without lights or glow, with stronger text and
  outlines, and goes back when the setting is turned off.
- Settings > Appearance > Display has an Interface scale from 80 to
  150 % and a Motion choice (System, Full or Reduced), where System
  follows the Windows animation setting.
- Settings > Hotkeys changes the Production tab's shortcuts: Change
  records the next keys pressed, keys used by another shortcut are
  refused with its name, and Reset puts the default back.
- The transport bar's readout marks a figure that runs high with an
  amber or red line, gives each figure a tooltip, and shows the free
  space while recording.
- The routing matrix and the mixer follow changes made in other views at
  once. The matrix mutes the crosspoint under the cursor (M) and names a
  monitoring bus that feeds a track, the stream or a channel.
- Each mixer strip shows its sends to Aux buses with a Pre/Post button,
  a level and a mute, a line with its send count and whether the monitor
  hears it, and a name button to rename it and set its colour.
- Inputs and processors can have a colour, and tracks can be renamed
  from the routing matrix; recordings name their tracks after them.
- Settings > Audio chooses each track's layout (Mono, Stereo, 5.1 or
  7.1) and says beside the track when a recording could not start with
  it.
- The patchbay moves a link before or after the fader (P) and aligns or
  spreads the selected boxes.
- Export stems in the Library writes each audio track of a finished
  recording as a WAV file named after its track, in a folder beside the
  recording.
- Go Live sends the VOD track to Twitch as a second audio track
  (Enhanced RTMP) when the routing has one; not yet tried against
  Twitch.
- Settings > Recording chooses which tracks a recording keeps and which
  canvas it records, or both. File names can carry the scene on air.
- Record and Go Live compose the scene at the size and frame rate of the
  first canvas of Settings > Video (smaller, at 30 fps at most, when
  only the software AV1 encoder is left), and draw text sources, folder
  slideshows and each layer's blend mode and filters, image masks
  included.
- In studio mode the Program shows beside the Preview, with fades and
  wipes mixed, and Record and Go Live show the PC Program, fades and
  wipes included.
- The preview draws each layer's filters.
- The source tree marks a source that waits, is lost or is not shown,
  with the reason in a tooltip and at the top of its menu.
- A window source finds its window again after that program restarts,
  by the program and the window's title.
- The virtual camera shows the program while an application watches it,
  and stops when Open Record quits.
- Settings > Advanced > System reports this computer's graphics, capture
  and encoder support.
- A video device source's menu lists the cameras and capture cards
  found through Media Foundation.
- Settings > Destinations checks a stream profile against the encoders
  this computer has, and has a Title section for the platforms that take
  one.
- The scenes file moves to format 8 (a display's region, video file
  sources), the audio routing file to format 8 (colours), the
  preferences file to formats 12, 13 and 15 (display settings, changed
  shortcuts, the tracks a recording keeps) and the destinations file to
  format 3 when a destination has a title. Earlier builds refuse these
  files as newer.
- Settings > General has a Language choice (System, English or Français),
  applied at once to every window; System follows the display languages Windows
  prefers. The choice is kept in the preferences.
- Settings > Audio changes the recorded tracks: a Record switch for each
  track, each track's AAC bitrate, the default track and the mix sent to
  streams. It offers only valid choices and changes nothing while a
  recording or stream runs.
- Settings > Audio has Simple and Advanced modes over the same routing:
  Simple lists microphones, desktop audio and applications with a
  volume, a mute and a checkbox per track; Advanced shows the routing
  matrix. The mode is kept in the preferences.
- Settings > General has the switch for checking for updates at startup;
  Settings > Privacy says that no telemetry or logs are sent and where
  each kind of data is kept; Settings > Advanced names the logs and the
  settings folder.
- Settings > Recording has an Output section: the recording format (MP4,
  MKV or WebM), the replay length and memory, and whether finished
  recordings are converted to classic MP4. The next recording uses them.
- Record writes the format chosen, and refuses by name one that cannot
  hold its video.
- Replay saves the last seconds of a recording or stream to the
  recordings folder, and Screenshot saves the preview as a PNG there;
  the status line names the file and offers Show in folder.
- A Library dock (Ctrl+Shift+L, or its button in windows 1360 px wide or
  more) lists the recordings with their age, duration, size and format,
  and can open their folder, convert a finished recording to classic MP4
  or delete it after a question.
- Finished recordings, MKV ones included, can be converted to classic
  MP4 on their own after a clean stop.
- The scenes rail has a collection button to open, create, duplicate,
  rename, remove, import and export scene collections. At the first
  start the old `scenes.json` is copied into the new `scene-collections`
  folder and left in place.
- Text sources are drawn with the system fonts in the preview, in Record
  and in Go Live; the item's menu sets the text, its alignment, size,
  colour and an outline.
- Slideshow sources show a list of images or a folder's images, with a
  duration per image, cut or fade, loop or stop, and shuffle, in the
  preview, in Record and in Go Live.
- The PC canvas has a rotation knob above a selected item (Shift turns
  in 15 degree steps), action-safe and title-safe areas that items snap
  to while shown, and menus by right click, Shift+F10 or the Menu key.
- Shift+Ctrl+H shows or hides an item, Ctrl+L locks it, Ctrl+F fits it
  to the canvas and Ctrl+R resets its transform, in the Sources list and
  on the PC canvas.
- Settings > Video sets the canvases: PC only, Mobile only, PC and Mobile,
  or Custom with up to four canvases, each with a shape, size and frame
  rate.
- Settings > Destinations has a Stream section for each destination:
  canvas, codec, bitrate, frame rate and audio.
- Settings > Recording has a File splitting section, by minutes or by
  size, and Record splits its files there, each part with its recovery
  journal.
- Go Live gives each destination the mix the audio routing selects for
  it, each mix encoded once.
- The summary beside Go Live tells screen readers how many frames the
  program lost or the stream left out, and its dot turns amber while
  that count rises.
- The mixer dock has a Patchbay tab in Advanced routing mode: links lit
  by the meters, processors' included, groups, search, a node menu, link
  gain in 1 dB steps, menus by right click or keyboard, and the view
  kept with the routing.
- Each input strip has a monitoring button (Mon, Only or Mon+), with the
  modes that would feed back disabled and the reason given.
- The preview captures displays through Desktop Duplication, with the
  pointer drawn in, on systems without Windows Graphics Capture.
- Audio tracks in MP4 and fragmented MP4 files also carry their name in
  a `udta/name` box, which ffprobe shows as the stream's name.
- The scenes file moves to format 6 (filter switches, text alignment and
  outline, slideshows, a video device's mode), the audio routing file to
  format 7 (each input's monitoring mode and sync offset, and a media
  file's loop), the preferences file to format 14 and the destinations
  file to format 2 when a destination has a stream profile. Earlier
  builds refuse these files as newer.
- A WAV file set as a media file input in `audio-routing.json` plays
  through the audio engine.

- The Production tab has a studio mode row above the preview: a switch,
  a choice of canvas (both, PC or Mobile), each canvas's Preview and
  Program, Swap and Transition, with Ctrl+Shift+S, T, X and K. The stage
  preview shows the Preview; recordings and streams show the PC Program.
- The Channels panel says when a channel is congested and how many
  frames it dropped, and the Go Live summary turns amber while a live
  channel is congested.
- The recovery report can dismiss a recording that cannot be recovered,
  after asking; it is not listed again unless the recording or its
  journal changes. A recording whose journal confirms only part of it
  can have that part copied.
- Settings > Audio has a routing matrix: sources as rows, tracks as
  columns, connected and set in 1 dB steps by pointer or keyboard, with
  undo.
- The mixer's meters show the audio engine's peak, hold, RMS and clip
  levels; a meter whose input stops updating drops to the bottom after
  half a second.
- The scenes file moves to format 2, which keeps a blend mode and
  filters for each item; a format 1 file is kept as
  `scenes.json.v1` at the first save, and earlier builds refuse format 2
  files as newer.

- Settings > Output, Video, Audio and Recovery show what this build
  does: the recorder's capture, size, frame rate and encoder, or why it
  cannot record; the audio inputs, the recorded tracks with their
  bitrate and the mix sent to streams; what the last check for
  unfinished recordings found and the 256 MiB reserve held while
  recording.
- Settings > Appearance > Display has a Preview quality choice: Full,
  Balanced or Low draws the preview at full, three-quarter or half size.
  The choice is kept in the preferences.
- The transport bar shows how long the stream has been on air beside
  Go Live, kept through reconnections; the stream summary reads its
  state and bitrate.
- Saved layouts can be renamed (F2 or Rename) and deleted from the
  Layout menu, by pointer or keyboard; a delete asks first.
- Each input strip of the mixer has a gain trim from -24 to +24 dB,
  applied before the input's effects, fader and meter; a drag or a held
  key is one undo step. The routing file and routing presets move to
  format 4 (older files read with no trim); earlier builds refuse
  format 4 files as newer.
- The preview draws fewer frames while drawing it takes too long, and
  still draws a scene or size change at once.
- The Matroska (MKV) writer takes FLAC and PCM audio tracks.
- A recording whose file can no longer be written, or whose capture or
  encoder failed, is stopped by the recorder, keeps its file and says
  why, while Go Live goes on.

- Settings > Recording has a Disk space section: under how many GB of
  free space Record says space is low (4 by default), and under how many
  it stops and does not start (1 by default). The next recording uses
  them. The preferences file moves to format 8; older files read with
  the defaults.
- An SRT destination takes a passphrase in Settings > Destinations, kept
  in the system's credential store like the stream key. An SRT address
  that carries a passphrase or stream ID says which field each belongs
  in. A saved passphrase is removed with Remove passphrase when the
  destination is edited.
- Record does not start when the disk is almost full, says when space
  runs low, and stops on its own before the disk is full, keeping the
  file; a 256 MiB reserve is held while it records so the last fragment
  can be written.
- A window source's menu lists the open windows by title, so a window
  can be chosen and its cursor shown or hidden.
- Recording file names follow a pattern set on the Recording page of
  Settings, with date, time and counter tokens; names are made safe for
  every system and never overwrite a file.
- The slider and the text field show the shared focus ring when the
  keyboard moves to them.
- The preview stops drawing while it cannot be seen (window minimised,
  hidden or covered) and starts again when it shows, without touching
  a recording or a stream.
- Pause and resume a recording from the timer beside Record: the paused
  span is cut out of the video and of every audio track on the canvas's
  frame grid, so the file plays on without a gap and the sound stays in
  step with the picture.
- Effect presets can be exported to a file and imported from one
  (`openrecord.effect-preset` JSON) from the effects editor.
- Effect presets can be renamed from the effects editor, and four built-in
  presets (Voice, Voice in a noisy room, Even levels, No clipping) can be
  applied to any mixer strip as one undo step.
- Sound in Go Live (ADR-0075): the program pipeline encodes the routed
  audio tracks once and streams the routing's streaming mix (the Master
  mix by default) with the picture, on the audio engine's clock. When
  the engine is not running, Go Live streams the picture alone and logs
  why.
- The Windows setup installs the virtual camera component next to
  `openrecord.exe`; Open Record still asks Windows to install the camera
  the first time it is turned on.
- Audio effects in the audio engine (ADR-0071): parametric EQ,
  compressor, lookahead limiter, noise gate and expander, delay, reverb
  and noise suppression, in chains of up to 16 on any mixer node, with
  per-effect bypass and wet/dry, click-free parameter changes and no
  allocation on the audio thread. The chains are saved with the audio
  routing and edited with undo through the routing service. A chain that
  replaces another, a node's first chain and a removed chain crossfade
  over 20 ms, and a NaN or infinite sample becomes silence before the
  first effect.
- Go Live (ADR-0072): the Go Live control streams the program to every
  enabled destination over RTMP or RTMPS, H.264 to every platform and
  AV1 only to a custom server, at the lowest bitrate the destinations'
  platforms document. The Channels panel shows each channel's status
  (connecting, live with its time and bitrate, reconnecting, failed with
  the reason) and retries a failed channel alone. A stalled destination
  never costs the recording a frame.
- Effects editor in the mixer: the FX button of a strip opens an editor
  over the preview to add, bypass, move and remove effects and set each
  parameter and the wet/dry mix; a slider drag is one undo step.
- Effect presets (ADR-0071): a node's chain saved under a name, renamed,
  deleted and applied to any node as one undoable edit, kept in
  `audio-routing.json` (format 3). The effects editor's Presets button
  lists them, saves the strip's chain under a name, applies one to the
  strip (one undo step) and deletes one after a second press.
- Audio in the app (ADR-0074): the app runs the real-time audio engine
  with the saved routing (Desktop Audio by default, through WASAPI
  loopback), and the Record button records the routed tracks in AAC next
  to the picture; when it cannot, the recording has the picture only and
  the status line says why. Smart Recovery keeps every audio track.
- Mixer strips: one per input, bus and track, with a fader, mute, solo,
  a pan on stereo strips, a stereo meter with peak hold and a clipping
  indicator, all from the keyboard, with undo.

- More file formats (ADR-0070): classic MP4 and QuickTime MOV with the
  index at the end, and Matroska (.mkv) and WebM (.webm) written cluster
  by cluster, so a Matroska file cut short keeps its complete clusters.
  Each takes one video track and up to 32 audio tracks. A codec and
  container matrix refuses a codec a format does not take before
  anything is written, with the reason; `docs/formats.md` lists what
  goes where.
- Smart Recovery (ADR-0073, ADR-0031): the whole fragments after a
  damaged one are kept, with each gap reported; the recovery journal
  (version 2) holds a CRC-32 per fragment, so a changed byte is found;
  repairs and validations show their progress; subfolders of the
  recordings folder are scanned without following links; Matroska and
  WebM recordings are repaired too. The report works from the keyboard,
  has Check again, keeps a whole recording as it is, and reuses a copy
  an earlier session made.

- Production workspace layout (ADR-0041): splitters beside the rails and
  above the mixer, by pointer or keyboard; buttons that show or hide
  each rail and fold the mixer; the mixer docked under the preview or at
  the foot of the right rail; a Layout menu that resets the layout,
  saves up to 8 layouts and shows a saved one; preview only with
  Ctrl+Shift+F (Cmd+Shift+F on macOS), Esc to come back. The layout is
  kept in `workspace.json` (format version 2; version 1 still reads).
  Settings > Appearance > Display offers Default, Focus on the preview
  and Large mixer, and Motion (System, Full or Reduced). Checked with
  headless GPUI tests on Windows 11, not yet looked at on screen.
- Glass controls v2: design tokens (type scale, control heights, icon
  sizes, elevation, glow, springs), violet and graphite buttons, switch,
  slider and segmented control with specular edges, 28 shared icons, one
  focus ring, tooltips (500 ms, at once on keyboard focus, Escape hides
  them), a keyboard-operable tab bar and segmented control. Transport
  bar v2: icons, a recording timer, Ctrl+Shift+R (Cmd+Shift+R on macOS)
  to start or stop a recording, and a tooltip on each disabled output
  that says why. Settings > Hotkeys lists the shortcuts.
- Pointer light, off by default (Settings > Appearance): the Production
  tab's glass panels catch a light from the pointer, never the preview;
  off with opaque surfaces or reduced motion.
- Headless UI tests (ADR-0040): GPUI test windows, render counters
  behind the `render-probe` feature and a counting allocator, with
  baseline figures in `docs/benchmarks.md`.
- Encode hot path (ADR-0050 and ADR-0051): the encoder's latency mode
  drives canvas pacing; the NVENC readout allocates nothing per frame
  once warm and converts to length-prefixed NAL units while it copies;
  the fMP4 writer stores those as they are and each RTMP destination
  copies them once; file syncs and journal records run on their own
  thread. Feed-to-packet latency and frames over budget are reported by
  the encode loop.
- Adaptive quantization in the NVENC mapping (ADR-0052): spatial AQ
  under every rate control but a fixed QP, temporal AQ where the GPU
  offers it. H.264 P6 and P7 with high-quality tuning, which gave no
  packet, now work: the mapping turns the presets' lookahead off.
- H.264 and HEVC next to AAC tracks in fragmented MP4 (ADR-0053), with
  B-frame delay carried into the audio edit lists.
- Design ADRs for what comes next (ADR-0060 to ADR-0065): graphics
  backend per platform, media pipeline, hardware encoder backends,
  storage layout, plugins and platform ports.

- Release workflow (ADR-0035): when the workspace version changes to a
  new version with its section in this file, CI builds the program for
  Windows x64, Linux x64 and macOS on Apple silicon, packs each with the
  license files and third-party notices, and publishes the release with
  checksums. Run by hand, it builds the archives without publishing. The
  version is still 0.0.0, so nothing is released yet.
- The Open Record icon on the program: embedded in `openrecord.exe` on
  Windows, where the window and the taskbar show it too; `Open
  Record.app` on macOS; an icon and a desktop entry next to the program
  on Linux (ADR-0035).
- One file to install or run per platform in each release: a Windows
  installer (current user, no administrator rights, Start menu shortcut,
  uninstaller), a macOS disk image and a Linux AppImage, each built and
  checked on its CI runner (ADR-0035).
- Update check (ADR-0036): a release build asks GitHub for the list of
  releases once per start, with no account, token or identifier, and
  shows a notice above every tab when a newer version is offered. On
  Windows, Update downloads the installer, checks its SHA-256 against
  the release's `SHA256SUMS.txt`, starts it and closes Open Record,
  which the installer opens again; elsewhere Download opens the release
  page. Nothing is installed while a recording runs. Settings > Updates
  shows the version, turns the check at startup off and has Check now.
  Development builds and version 0.0.0 never check.
- Recordings folder in Settings (ADR-0027): the Recording page shows
  the folder recordings go to and offers Choose…, Use default
  (`Videos\Open Record`) and Open folder. The choice is saved in the
  preferences (format version 6; versions 1 to 5 still open). The
  folder is checked when chosen and at every start; if it cannot be
  used, recording does not start, says why in one sentence, offers a
  link to the Recording page and writes nothing elsewhere. Logs say
  "custom folder" or "default folder", never the path.
- Show in folder: after a recording is saved, the Production status
  area offers Show in folder until the next recording starts. It opens
  the file manager with the file selected, or says calmly that the file
  was moved or deleted.
- Exposure tracking (ADR-0034): on Windows, the app knows whether a part
  of its window can be seen. It counts as hidden when opaque windows
  cover all of it, or when the window is minimised or on another virtual
  desktop. It also counts as hidden when the displays are off or the
  session is locked. When unsure, it counts as visible. Resource
  sampling in Production is gated on it over the whole tab (not yet
  checked live while covered). The preview canvas can stop the same way,
  through `crates/ui/src/exposure.rs`. On macOS and Linux nothing
  changes.
- The virtual camera installs itself (ADR-0033): on Windows, pressing
  Virtual camera while its component is not installed opens a small
  dialog with the camera's name (prefilled with "Open Record") and
  Install. Windows asks for permission once; Open Record then copies the
  camera component from next to its executable into Program Files,
  registers it, adds the account to the camera's allow-list and starts
  the camera under that name. Settings > Virtual camera renames the
  camera (a running camera restarts) and removes the component after a
  confirmation. The name is kept in the preferences (format version 6;
  versions 1 to 5 still open). `cargo run -p xtask -- camera-source`
  builds the component and puts it next to the app. The install has run
  on one machine; no application has shown the camera yet.
- Arranging sources on the PC canvas (ADR-0029): click an item to select
  it (the Sources list follows), drag it to move it, drag one of its
  eight handles to resize it (corners keep the aspect ratio unless Shift
  is held) or Alt-drag an edge to crop it. Items snap to the canvas
  edges and centre and to each other, with guides. Arrow keys move the
  selected item by 1 pixel, 10 with Shift. A drag or a held arrow key is
  one undo step, and Escape cancels a drag. The item menu gains Fit to
  canvas, Stretch to canvas, Center and Reset transform.
- Recovery at startup (ADR-0031): the app scans its recordings folder
  for recordings left by a crash, without blocking the window and
  leaving out the files being recorded. A calm notice above every tab
  opens a report that says, per recording, what it is and what can be
  kept. "Repair to a copy" writes and checks a new file next to the
  recording; the original can then be removed, only after a question
  that names both files and says when the copy is partial and how much
  is lost. Nothing is removed without it. Logs carry counts only.
- Record button in Production (ADR-0027): on Windows it records into
  `Videos\Open Record` with a recovery journal, in a file named after
  the local date and time. The button shows the time recorded; the
  status line shows the file's name or why it failed. Not available on
  macOS and Linux yet.
- Progress treemap of `TASK.md` in `docs/progress/treemap.svg`, shown in
  the README: one tile per section, sized by its checklist items
  (sub-items included) and coloured by the share checked.
  `cargo run -p xtask -- treemap` writes it, and `treemap --check` fails
  when it no longer matches `TASK.md`.
- Real-time audio engine on Windows (ADR-0019 to ADR-0022): WASAPI
  loopback capture of output devices, drift-corrected A/V sync, a
  routing graph (six tracks by default, buses, pre- and post-fader
  sends, a mix per destination) with presets saved in
  `audio-routing.json`, and multitrack recordings: each routed track is
  encoded to AAC-LC with Windows Media Foundation and written next to
  an AV1 video track in fragmented MP4, cut to the video to the sample.
  No microphone has been opened in a test.
- Stream output (ADR-0023): publishing to RTMP and RTMPS (H.264 and AAC,
  and HEVC and AV1 over Enhanced RTMP) with verified TLS, fan-out to
  several destinations with congestion control per destination, jittered
  reconnects and live status. Tested against local servers only.
- Scenes and sources in Production (ADR-0026): a scene collection saved
  in `scenes.json`, with nested scenes, groups, visibility, lock,
  duplicate, rename, reorder, undo and redo, import and export of scene
  files, context menus and per-OS shortcuts. Seen on Windows 11 only.
- Program preview (ADR-0028): the PC canvas in Production shows the
  active scene, drawn on the CPU at the canvas's size while it is on
  screen. Display sources capture the display chosen in their menu (with
  or without the cursor), image sources show a PNG, JPEG, BMP, GIF or
  WebP file chosen in a file dialog, and color sources fill with one of
  six colors; any item but a group can be fitted to the canvas. Display
  capture works on Windows only; seen on Windows 11.
- Smart Recovery scanner and repair (ADR-0025): recordings left by a
  crash are found and classified against their journal without being
  modified. Each can be copied to `<name>.recovered.mp4` (its complete
  fragments), and the copy is checked byte for byte against the
  original. An original and its journal are removed only on request,
  after that check passes.
- GPU recording path on Windows (ADR-0017, ADR-0018), verified on an
  NVIDIA RTX 3090 Ti only:
  - `openrecord-gpu`, a new GpuInterop layer: one shared Direct3D 11
    device per pipeline, a context guard that holds a mutex and
    `ID3D11Multithread`, texture pools, readback, GPU timers.
  - Windows.Graphics.Capture can deliver frames as pooled Direct3D 11
    textures instead of copying them to the CPU.
  - A Direct3D 11 compositor (`D3d11Compositor`) that fits sources onto
    an NV12 canvas, and a layer scene model with a CPU reference
    compositor. GPU and CPU output match within the stated tolerance.
  - `openrecord-nvenc`: H.264 and HEVC through NVENC, loading
    `nvEncodeAPI64.dll` from System32 at run time (driver 570 or newer),
    reading the compositor's textures. The NVENC 13.0 structures are
    transcribed from the MIT crate `nvenc` 0.1.0 and checked against
    `nvidia-video-codec-sdk` 0.4.0. A live smoke test guards them with
    canary bytes.
  - Fragmented MP4 gains H.264 (`avc1`/`avcC`) and HEVC (`hvc1`/`hvcC`)
    tracks, with an edit list when B-frames delay presentation.
  - Live 1080p60 screen recordings: both NVENC codecs kept 60 fps with
    no dropped frame, under 10 ms encode latency at p95 and 1 to 4 % of
    one CPU core; rav1e at that size encodes under 4 fps
    (`docs/benchmarks.md`). The screen changed up to 42 times a second
    in the H.264 runs but under 3 times a second in every HEVC run, so
    HEVC under real motion is not measured yet.
  - Media Foundation decodes NVENC files with and without B-frames,
    every picture in place. ffprobe decodes the committed 10-frame H.264
    and HEVC clips on the Linux CI runner.

- Native GPUI application shell with the black and violet Glass UI: Dark
  Glass and Light Glass themes with opaque fallbacks; live window
  opacity, background blur (None, Frosted, Mica) and glow settings;
  reusable components (glass panel, buttons, toggle, segmented control,
  keyboard-accessible slider, tab bar); Production, Settings, Display
  and Marketplace tabs. Verified on Windows 11 only.
- Glass UI refresh: graphite near-black Dark Glass; a continuous
  Background blur slider (0 = crisp, above 0 the system blur plus a frost
  veil) with an Acrylic or Mica material; an Ambient light setting for
  two static coloured lights behind the glass and the specular rim and
  sheen on glass surfaces; redesigned sliders, switches, segmented
  controls, buttons and tab underline; glow defaults to a light 20 %.
  Nothing animates or tracks the pointer. Seen on Windows 11 in Dark
  Glass only.
- Production workspace: a preview-dominant layout with scenes and
  sources, a collapsible mixer, a channel list from your destinations
  with a go-live switch per channel and an "Add a channel" shortcut to
  Settings, on-demand Chat and Performance drawers (Ctrl+Shift+C and
  Ctrl+Shift+P, Cmd on macOS; Ctrl+Shift+M collapses the mixer; Esc
  closes), a transport bar whose disabled controls say what is missing,
  a virtual camera control driven by its port, and a compact
  CPU/GPU/RAM/VRAM readout sampled once a second only while the tab is
  shown. Seen on Windows 11 only.
- Streaming platform catalog: 23 platforms plus a custom server, sourced
  from official pages, with brand marks from Simple Icons for 15 of them;
  a destination service with validation; destinations saved atomically
  to `destinations.json` in the per-user local config directory; stream
  keys stored in the operating system's credential store (Windows
  Credential Manager, macOS Keychain, Linux Secret Service).
- Live performance figures (ADR-0015): process and system CPU and
  memory on Windows, Linux and macOS, and on Windows the GPU busy
  percentage and this process's dedicated video memory, shown in the
  Production readout and Performance panel. Verified on Windows; Linux
  and macOS run on CI only.
- Display settings (theme, opacity, blur, material, light, glow, opaque
  mode) are saved in `preferences.json` and restored at the next start;
  a corrupt file is set aside and a newer one is never overwritten.
- Settings tab with a page per category: add, edit, switch on or off and
  remove streaming destinations through a searchable platform picker and
  a validated form whose stream key field stays masked and never copies
  to the clipboard; an Accounts page listing sign-in platforms. "Add a
  channel" in Production opens it on Destinations. Verified on Windows
  11 only.
- Virtual camera preview (Windows 11, ADR-0016): Open Record can appear
  as a webcam through a Media Foundation session camera fed by a camera
  source DLL over a secured shared-memory ring. It needs a one-time
  installation with administrator rights, and no application has shown
  it yet. A Linux v4l2loopback writer is included but untested.
- Initial repository scaffolding: `README.md`, `TASK.md`, draft `LICENSE`,
  `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `SECURITY.md`, `NOTICE`,
  `AUTHORS`, `.gitignore` and project assets.
- Cargo workspace layout with crate skeletons under `apps/` and `crates/`.
- Initial Architecture Decision Records (ADR) index and ADRs 0001–0013.
- Recording use case (ADR-0011): `Recording::start` / `stop` wires
  capture, frame conversion, encoding and muxing into a file on dedicated
  canvas, encode and mux threads, driven by the domain recording
  lifecycle.
- Constant-rate recording canvas (ADR-0012): captured frames are paced
  onto a grid at the canvas frame rate and, while the source is idle, the
  last frame is repeated, so on-change sources still reach the file in
  complete fragments. Recordings are constant frame rate.
- Fragmented MP4 scanner (ADR-0012): `scan_fragmented_mp4` finds the
  readable prefix of a cut recording, with its fragments, samples and
  duration.
- Durable checkpoints and recovery journal (ADR-0013): a sync policy for
  recordings, and a checksummed journal next to each recording that
  records how much of it is on stable storage and whether it was stopped
  cleanly.
- CPU frame converter (ADR-0011): BGRA/RGBA to I420/NV12 with aspect-fit
  area-average scaling, BT.709 and BT.601 limited range. The
  `FrameConverter` port replaces the unused `CompositorPort` stub.
- Fragmented MP4 muxer for AV1 (ADR-0010), written in-house; the Linux CI
  runner decodes its output with ffprobe.
- Software AV1 encoder backed by rav1e (ADR-0009), the cross-platform
  fallback; encoders expose their codec configuration record.
- Windows display capture through Windows.Graphics.Capture (ADR-0008):
  display enumeration, CPU readback with measured cost, media-clock
  timestamps, resize and source-loss events. Verified live on three
  displays.
- Recording and streaming-destination lifecycle state machines in the
  domain, with bounded exponential reconnection backoff.
- Third-party CI actions pinned to reviewed commit SHAs.
- ADR-0007: media clock (`MediaClock`, system and manual clocks, exact
  timestamp rescaling, frame-rate helpers), cancellation tokens, the
  encode loop (no packet dropping, busy retry, graceful and abort
  exits), a headless capture-to-encoder harness and
  `docs/architecture/threading.md`.
- ADR-0006 defines the capture port: async `VideoCapturePort` /
  `AudioCapturePort` factories, sync capture sessions, bounded frame and
  event queues with a drop-newest overflow policy, a `CaptureEvent`
  lifecycle stream, recoverable vs. unrecoverable device loss and OS
  permission probing. `NullVideoCapturePort` and `NullAudioCapturePort`
  fixtures ship with a session/pump split for deterministic tests.
- `ChannelLayout::from_channel_count` in `crates/media-core`.
- `cargo run -p xtask -- check-architecture` enforces the crate layering
  of ADR-0002 and ADR-0004 (no adapter-to-adapter dependencies, GPUI only
  in the UI crate, third-party allow-lists for the inner layers) and runs
  in CI.
- ADR-0005 defines the encoder port: sync `VideoEncoder`/`AudioEncoder`
  traits on the hot path, async `EncodingPort` factory, capability
  matrix with discriminated-union rate-control modes, GOP and latency
  configuration, `EncodedPacket` with `bytes::Bytes` payload, and a
  typed `EncoderError`. The `NullBackendRegistry` fixture backend ships
  so the composition root can exercise the port before real backends
  land.
- `crates/media-core` gains `FrameRate`, `ChannelLayout`, color-space
  value objects (`ColorPrimaries`, `TransferFunction`,
  `MatrixCoefficients`, `ColorRange`, `ColorSpace` with presets),
  `GpuTextureHandle`, `VideoFrame`, `AudioFrame`.
- ADR-0004 pins `gpui = "0.3.0"` and `gpui_platform = "0.3.0"` from
  crates.io, with per-target feature selection, and opens a minimal
  native window (Windows verified, RTX 3090 Ti, D3D 11.1).
- Progress tracking file `docs/progress.md` and benchmarks scaffold
  `docs/benchmarks.md`.
- GitHub pull request and issue templates under `.github/`.

### Changed

- `preferences.json` moves to formats 28 to 31 (the sources kept live, how
  a delay goes down and what a fault does; three settings no page offers
  yet; the graphics card and the threads; the codec of recordings), and a
  plugin whose component makes sound needs a manifest of format 3. Earlier
  builds refuse these files as newer.
- Before a save rewrites a settings file of an older format, the scenes
  apart, the file is kept beside it as `<file>.last-v<format>`, one for
  each format; a file that could not be read keeps a name of its own and is
  never replaced.
- Titles and categories are sent once the stream runs, not before it
  starts, and the notice of one that was not set names the channel.
- An audio change that cannot be saved is used all the same, and the mixer
  and Settings > Audio say that it is not saved and why.
- Settings > Privacy names what connects by itself: web pages, network
  videos and network sounds, the chat's sign-in, and the titles at Go
  Live.
- The settings files move forward again: `preferences.json` to formats
  24 to 27 (a delay per channel, its storage and shortcuts, Competitive
  Protection, what plays meanwhile), the scenes file to formats 12 to 17
  (opacity, plugin sources, scale filters, tall-canvas widgets, web
  pages and network videos), `audio-routing.json` to formats 10 to 12
  (sidechain and conditional nodes, Opus tracks, device outputs),
  `workspace.json` to format 3 once a panel has had a window of its own,
  `studio.json` to format 2 (the stinger), and a settings export that
  holds studio mode, buffer sizes, the relay or the web page switch to
  format 2. Earlier builds refuse these files as newer.
- Building Open Record needs CMake, for the bundled Opus encoder.
- The shortcut that lowers the Instant Delay is Ctrl+Shift+J;
  Ctrl+Shift+N opens the notifications only.
- When two views ask a camera for two formats, the one on air wins and
  the other view says so.
- A stream ends by itself, saying why, when its capture or encoder
  failed, or after a minute with every channel failed.
- The replay buffer and the Instant Delay read one store instead of
  keeping two copies of the stream.
- While Windows' transparency effects are off, the window and its panels
  are opaque.
- The window opens where it was left, on the displays connected now.
- The Windows program needs no Visual C++ runtime any more.
- The recordings library moves deleted recordings to the Windows Recycle
  Bin with their recovery journal instead of removing them for good, and
  refuses a delete Windows would make permanent; on macOS and Linux
  Delete is disabled for now (ADR-0228, ADR-0241).
- `preferences.json` moves to formats 16 to 23 (the window's place, the
  adaptive policy, the Instant Delay settings and folder, the language
  and the startup scan, background shortcuts, system notifications and
  the output encoder settings), the scenes file to formats 9 to 11 (chat
  widget, alert widget, media playlists and audio files) and
  `audio-routing.json` to format 9 (FLAC and PCM tracks); studio mode is
  kept in `studio.json`. Earlier builds refuse these files as newer.
- Record and Go Live capture the active scene instead of the primary
  display, once the active scene holds an item; without a scene they
  keep the display. A scene whose sources cannot be drawn records black,
  and the line under Record says so.
- With an H.264 encoder, Record and Go Live share one capture and one
  encoder: a stream joining a recording switches the encoder to the
  stream's bitrate and back when it leaves. Pause is not available while
  live, and Go Live asks to resume a paused recording first.
- Folding 7.1 to 5.1 keeps each back channel at full level and adds its
  side at -3 dB, as FFmpeg does; before, both were at -3 dB.
- A release build of the Windows program opens no console window.
- `audio-routing.json` and exported routing presets move to format
  version 2 with the effect chains; version 1 files open with no effects.
- `preferences.json` moves to format version 6: version 3 adds
  `check_for_updates`, version 4 the pointer light's `pointer_sheen`,
  version 5 the recordings folder and version 6 the virtual camera's
  name. Older files are read with the check on, the pointer light off,
  the default folder and the default camera name. The
  Privacy page names the one connection Open Record opens on its own,
  the update check (ADR-0036).
- The program preview draws on the GPU on Windows (ADR-0030): Direct3D
  11 composes the scene at the preview's size and only that image is
  read back. In release, a 3440×1440 display fills a 1920×1080 preview
  in 4.9 ms from the read-back capture the app uses (2.0 ms from a GPU
  texture), where the CPU renderer took 38 ms, and the preview keeps 30
  frames a second at every size up to 2560×1440. At the app's default
  preview size it is about as fast as the CPU renderer, as long as the
  capture's frames are uploaded. The CPU renderer remains the fallback,
  and the renderer on macOS and Linux. The preview still shows at most
  30 frames a second, and its capture still reads every frame back to
  the CPU.
- The Display tab is gone: theme and glass settings are on the
  Appearance page of Settings, which scrolls when the window is short.
  The tabs are Production, Settings and Marketplace.
- Open Record draws its own title bar on Windows: logo, name, the tabs,
  and minimise, maximise and close buttons in the theme (close turns
  red). Windows still handles dragging, snapping, double-click and
  resizing at the edges. macOS keeps its traffic lights. Seen on Windows
  11 only; Linux and macOS only compile. The window is at least
  960 × 600.
- Sliders move by 1 % (arrows), 10 % (Page Up and Page Down) or to an
  end (Home and End); a click or drag picks the nearest whole percent,
  and the fill and thumb glide to the new value.
- Shorter copy: settings captions, Production status lines, destination
  and account pages are cut to one short sentence where they can be.
- Motion: tabs and settings pages fade in as they rise into place, the
  tab underline and settings streak grow from their middle, switches
  slide, and a scene or source just created slides into its list. Each
  plays once; nothing loops.
- Debug builds show a "developer-mode" badge next to "pre-alpha".
- Dark Glass background: a black tint, RGB 10, 8, 10, at every window
  opacity, so a see-through window reads as tinted black glass; the
  frost veil only makes it denser. Panels stay graphite.
- Appearance has an "Opaque canvases" switch, on by default: the preview
  canvases stay solid whatever the window opacity. The preferences file
  moves to format version 2; version 1 files are read with the switch on.
- `FrameConverter` and `VideoEncoder` declare the frame storage they
  produce and accept, and `Recording::start` refuses a plan whose
  converter and encoder disagree.
- rav1e in `ZeroLatency` mode uses a one-frame lookahead: 4 frames of
  encoder delay instead of 13.
- Muxing port: sinks must support `sync_data`, writers report checkpoints;
  `Recording::start` takes a `RecordingOutput` (sink and optional
  journal).
- Draft license 0.2: commercial use of Open Record and of the content it
  produces is permitted; selling the software and using its code,
  components or core functionality to build a competing product are
  prohibited (`LICENSE` §3.5, §3.6, definition 1.7). Still a draft
  pending legal review.
- `rust-toolchain.toml` pinned to `1.100.1` to satisfy GPUI 0.3.0's use
  of `trim_prefix_suffix` (unstable in Rust 1.99).
- Workspace minimum Rust bumped to `1.100`.
- `apps/desktop` now depends on every adapter crate so the released
  dependency graph is audited in one place.
- Removed unused workspace dependencies (`anyhow`, `bytes`,
  `parking_lot`, `crossbeam-channel`, `tokio`) until an ADR brings them
  back for real use.

### Deprecated

- N/A.

### Removed

- `tools/virtual-camera/install.ps1` and `uninstall.ps1`: the app
  installs and removes the camera component itself (ADR-0033).
  `status.ps1` stays as a read-only check.

### Fixed

- The sound of a recording, a stream and the replay buffer was lost for
  good when the computer slept for more than ten seconds. It goes on with
  the picture now, and exported tracks keep the time slept as silence.
- Holding the shortcut of Record started and stopped the recording over
  and over. Record, studio mode, the studio commands and the panels act
  once per press.
- A scene kept only its top left part on a canvas, a projector or a
  virtual camera smaller than the stage; the whole stage is drawn now.
- A moment marked "Never replay" could come back in the replays that fill
  a delay, and a scene of another collection could be shown instead of the
  one chosen.
- On a computer without NVENC, a delayed stream had no clip, and its slate
  could be in another encoder's format.
- A stream whose channel is on WHIP goes live while recording, and one
  whose own encoder does not open no longer takes the others with it.
- Switching off or removing a live destination in Settings left it on the
  air, and so did a switch made while the stream was starting. Through a
  relay, Open Record says that the channel is stopped at the relay.
- A YouTube title could go to a broadcast scheduled for another day.
- The software AV1 encoder could spoil the seconds after a picture that
  stayed still for long, at a fixed or variable bitrate.
- A picture that took a little over its time to compose cost two; a 60 fps
  program could be left with 30 new pictures a second.
- Videos: the sound of many MP4 and MOV files came 45 ms before its
  picture, and that of MKV files with AAC 21 to 23 ms after. A video replaced while its
  source was hidden is read again.
- A screenshot in studio mode shows the Program, not the scene being
  prepared.
- With a recording on two canvases, `{scene}` names the scene of each.
- A recording of the display, started with nothing in the scene, says that
  a source added since is not in it.
- A refused start says its own reason, and the low space line goes away
  once there is room.
- Exporting stems could close Open Record on a track named with an accent
  or an emoji. The export now says which tracks it leaves out.
- Finishing a recording of many hours as classic MP4 or MOV took long.
- A finished recording that was moved or deleted in the file manager is no
  longer reported at the next start.
- The recovery report called a recording that another program holds open
  lost; it now says to close that program and check again. An original that
  could not be removed after its repair lost its journal; it keeps it.
- The upload check estimated too little for a landscape stream beside a
  portrait one, and the health of a stream said nothing with every channel
  on the Mobile canvas.
- The studio row says when a stinger is drawn as a cut because its folder
  is gone, and choosing Stinger again reads the folder.
- A camera that refuses the format on air no longer makes the picture go
  every few seconds, and a scene that asks for one camera in two formats
  always gives it the format of the source added first.
- The last change of a display could be missing from the preview under
  load.
- Removed chat messages also leave the alerts, no YouTube message or alert
  is lost when a request fails, and bytes from Twitch or a network sound
  are no longer lost on Windows.
- A microphone monitored on the default device is recorded a second time
  by Desktop Audio: the mixer now says so.
- Menus, the effects editor and the pickers fit in a panel's own window
  and scroll to the entry the arrows reach; a name being typed is kept as
  the panel changes window.
- The window froze while a recording paused beside a stream, or while an
  audio device opened with the Instant Delay page shown.
- In French, the reasons given by the recovery report, the folders, the
  routing, the relay and the audio devices are in French.
- A projector nobody can see stops drawing.
- Displays, regions and windows were missing from Record and Go Live with
  NVENC and from the virtual camera, while the preview showed them. The
  repair is tested on the software renderer, not on NVENC yet.
- A recording lost the first sounds of each track, and the last ones when
  it was stopped while live; the files now start and end with their
  sound.
- After a graphics driver reset, Record and Go Live failed until a
  restart, and the preview's displays stayed lost.
- A still screen with B-frames could stop a recording with NVENC.
- Open Record could crash when it asked Windows whether it can capture
  the screen.
- A third canvas going live streamed without sound.
- Two soloed buses heard each other, and a monitored device that was also
  recorded could feed back.
- A window resized without drawing again stayed at its old size, and a
  camera that stopped sending without an error stayed black.
- Editing a source on air blinked or restarted it; it now stays on air
  until its new picture is ready.
- Items turned inside a stretched group, or cut by the edge of a nested
  scene, were not drawn. Photos ignored their EXIF rotation, and
  right-to-left text was laid out backwards.
- Every part of a split recording is converted to MP4, not the first
  only, and a conversion that failed says so.
- Closing the window waits for a replay or a screenshot being saved.
- Deleting a recording that is still being written is refused, and a
  repair keeps the disk's stop level free.
- Stems stay in time across a gap in the recording, and are offered for
  MP4 and MOV.
- Removing a destination revokes its account at the platform, and an
  imported destination never takes a key saved for another.
- An update is refused while a stream runs, and Open Record opens again
  when its installer fails.
- Mixer controls no longer cover one another, every Production button is
  reached by Tab, and text on the bare window stays readable at any
  opacity and blur.
- Shortcuts pressed while recording a new one no longer act.
- At an interface scale other than 100 % the preview canvases are drawn
  at the right size.
- After a scene collection switch, the new collection's active scene
  goes on air, and a drag or the source inspector of the old one ends.
- A recording on a pipeline of its own that ended is stopped, and every
  way a recording ends says why.
- The focus goes back where it was when the notifications close.
- A recording with NVENC whose write found the disk full kept the
  256 MiB reserve; like the software encoder's, it now gives the reserve
  back, finishes the file and stops.
- Record into WebM with AAC sound failed only once the recording ran; it
  is now refused by name before it starts.
- Quitting while a finished recording was being converted to MP4 could
  leave a partial file; the conversion is now cancelled at exit.
- Settings > Audio went stale after an undo in the routing matrix or a
  change in the patchbay; it now follows them.
- A held link gain key in the patchbay made one undo step per repeat,
  and a held key in one routing view and a drag in another could merge
  into one undo step; each gesture is now one step of its own.
- Patchbay links stayed lit at their last level after the audio engine
  stopped rendering a node; like the meters, they now go out after half
  a second.
- Below about 35 % window opacity, panels let too much of the desktop
  through for their text to stay readable; they now thicken up to 87 %
  and faint text moves toward the muted colour, so every panel colour
  meets WCAG AA at any opacity and blur. A switch that is on and a
  slider's fill have an outline that shows on any panel.
- The platform filter of the add destination picker ran past a 960 x 600
  window; it now wraps onto a second row.
- The pointer over the PC canvas kept its old shape when it moved onto a
  handle until something was drawn again; it now changes at once.
- A recording with NVENC whose file could no longer be written, or whose
  capture or encoder failed, kept running; it now stops on its own,
  keeps the file and says why.
- A recording with the software encoder whose write found the disk full
  lost its last part and kept the 256 MiB reserve; it now gives the
  reserve back, finishes the file and stops.
- The stream left out a packet with a repeated timestamp but still sent
  the pictures that depend on it; it now leaves them out too, up to a
  keyframe it asks for.
- After the GPU was lost (for example in a driver reset), the preview
  stayed on the CPU for the rest of the session. It now draws on the
  CPU only until a new GPU device is ready, then goes back to the GPU.
- A packet with a repeated or backward timestamp failed the whole
  recording. It is now left out and logged, and video resumes at the
  next keyframe.
- Pause was refused for recordings in the app, because the part that
  marks the file as in use did not pass pause and resume on.
- Faint text, and the knob of a switch that is off in the Light theme,
  now reach WCAG AA contrast on the surfaces they are drawn on.
- The source tree's eye, lock and group buttons and the window buttons
  have names for screen readers, and the source tree's buttons show a
  tooltip.
- Lowering the limiter's ceiling clipped a loud sound already in its
  lookahead; each sound now keeps the ceiling it entered with.
- The noise suppressor cut the first sound after silence by 2.7 to
  4.1 dB; it now loses 0.12 to 1.38 dB depending on where the sound
  starts.
- A pre-fader send with a channel route beyond its source could crash
  the audio mixer; such a route is now refused with the reason.
- Removing a bus, or changing a bus or track between stereo and mono,
  while it carries sound made the signal jump at once; the old path now
  fades out over one 10 ms block first (in tests the largest step fell
  from 0.497 to 0.061).
- The software AV1 encoder at a variable bitrate wrote far above its
  target (about 1.4 Mbit/s for 150 kbit/s); it now stays near it, and a
  setting it cannot honour is refused by name.
- `cargo run -p xtask -- camera-source` put the camera component in
  `target` even when cargo builds elsewhere (`CARGO_TARGET_DIR` or a
  `.cargo/config.toml`), so the app it was built for said it had no
  camera component. It now uses cargo's own build folder.
- Ctrl+Z and Ctrl+Y typed in a text field of the mixer undid the last
  routing edit; they now stay in the field.
- The app no longer aborts at startup with "unable to initialize Windows
  OLE": the AAC encoder probe left the main thread in COM's
  multithreaded apartment before the window toolkit started.
- Smart Recovery counted every AAC track one encoder priming too long,
  so a finished recording with sound did not match its journal.
- Canvas: the outline and handles of an item with bounds hug the
  picture drawn inside them, so a picture contained in wider bounds no
  longer shows empty bands inside its outline; clicks, snapping and
  Center follow the picture too. Resizing such an item makes the new box
  its bounds, and switches it to Stretch when the box no longer has the
  picture's aspect ratio.
- Canvas: during a fast drag the outline no longer runs ahead of the
  picture; both show the frame on screen. The preview draws an edit as
  soon as it is made instead of at its next tick, and the canvas shows a
  frame as soon as it is published.
- CI: Windows `cargo fmt` (CRLF checkouts, fixed with `.gitattributes`),
  Ubuntu build (GPUI's Linux system libraries now installed) and
  cargo-deny (private crates and workspace path dependencies).

### Security

- What is installed is the very plugin package that was shown: another one
  signed with the same key and the same fields is refused.
- A key pasted in a server address, and the requests of the HTTPS client,
  stay out of the log at every level.
- The profile of a web page source, its cookies included, is removed when
  Open Record closes, and the copies a check of the settings left in the
  temporary folder at the next start.
- The plugin templates keep the publisher's signing key out of the
  plugin's folder.
- A damaged MP4 can no longer ask the stem export for gigabytes, and a
  local program can no longer hold a platform sign-in open.
- Every line of the log goes through the same redaction as the crash
  logs: keys, tokens, URL paths, the user's folder and name.
- On Windows, plugin and web page processes run with a restricted token
  and write only in their own folder (ADR-0269, ADR-0313).
- A plugin that sends media nobody asked for is stopped, and a version a
  registry revoked is refused however it is packaged.
- CI runs cargo-audit beside cargo-deny, and random hostile input is read
  by the RTMP, WHIP, SRT, chat, registry, browser and settings readers.
- Plugins start only after the user allowed them in a permission
  prompt, never in safe mode; on Windows each plugin process runs in a
  job object with its memory limit and processor share, inherits only
  its pipes and ends with Open Record (ADR-0269).
- Crash logs remove keys, paths and quoted names before they are
  written.
- `docs/security/threat-model.md` and `docs/security/privacy.md` give
  the threat model, the privacy model and data retention; malformed-input
  tests cover the file, media, network and plugin readers
  (`docs/security/fuzzing.md`), and `cargo run -p xtask --
  check-secrets` fails on a tracked file that looks like a key or token.
- Added a security policy (`SECURITY.md`) and clarified that Open Record is
  pre-alpha scaffolding with no shipping binaries.
