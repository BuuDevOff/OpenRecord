# ADR-0331: The chat and alert widgets on every canvas of the app

- **Status:** accepted (2026-12-23, by the owner)
- **Date:** 2026-12-22
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 5.2, 10.5 and 10.6; ADR-0232 and ADR-0239 (the
  widget sources, their editors and the alert service); ADR-0255 (chat
  joined when the user opens it); ADR-0305 (alerts from the platforms'
  chats); ADR-0180 and ADR-0273 (the virtual camera and the studio's
  Program); ADR-0276 (canvases beside the program).
- **Code:** `apps/desktop/src/widgets.rs` (`Widgets`);
  `apps/desktop/src/preview_media.rs` (`PreviewMedia::with_widgets`);
  `apps/desktop/src/recording/links.rs` (`SceneLinks`);
  `apps/desktop/src/recording/windows.rs` (`SceneSource::widgets`,
  `with_scene_inputs`);
  `crates/ui/src/views/production/scenes/widget_settings.rs` (what the
  menu says of a test alert). Tests: `apps/desktop/src/widgets_tests.rs`,
  `apps/desktop/src/recording/windows/widget_tests.rs`,
  `apps/desktop/src/recording/windows/canvases/tests.rs`.

## Context

A chat or alert widget could be added to a scene, edited and tested, and
a program canvas or a preview could draw it once given the chat and the
alerts, but nothing the app composes was given them. Both previews,
Record, Go Live, the canvases beside the program and the virtual camera
therefore left the widget out and said it was not drawn.

Each of those canvases has inputs of its own and may run while the others
do not. What a widget shows must still be the same everywhere: the same
messages as the Production panel, and one alert at a time, whatever
number of canvases show the widget.

## Decision

1. **One chat and one alert service for the whole app.** The composition
   root takes them from the services of the views
   (`Widgets::of(&UiServices)`) and hands clones of the same two
   references to the two previews, the program and the virtual camera.
   An alert's place in time belongs to `AlertService`, on its own clock,
   so every canvas showing a widget shows the same alert at the same
   moment, and Skip or Clear in the widget's menu acts on all of them.
2. **They travel with the scene.** `SceneSource`, which every canvas of
   the app is composed from, carries `widgets`; `with_scene_inputs`, the
   one function that gives a canvas its inputs, hands them on. The
   program with NVENC, the software encoder's scene, the canvases beside
   the program (which clone the program's `SceneSource`) and the camera
   get them without wiring of their own. `SceneLinks` groups what a
   composed scene shares with the views, the Reconnect hub and the
   widgets, so the program's builder takes one argument for both.
3. **A widget only shows.** Drawing one joins no chat, opens no
   connection and reads no key: a chat widget shows the chats the user
   joined by opening the chat (ADR-0255), and is empty until then. An
   alert widget shows what the alert service receives, today the test
   alerts of its menu and what ADR-0305 brings from the chats.
4. **Nothing at launch.** The renderers are values without state; the
   system's font folders are read when the first widget or text is
   drawn, on that widget's helper thread, never on the canvas's.
5. **A test alert goes on air.** Since every canvas draws it, a test
   alert sent while recording or live is recorded and streamed. The menu
   used to say that nothing is sent to a platform; it now says that a
   recording or a stream shows it, in English and French. Holding test
   alerts back from the outputs was left out: the user would then test
   something the audience does not get.
6. **Only what is drawn takes alerts.** A test alert is refused, and the
   menu says why, while nothing draws its widget; the alerts of a widget
   go with its last drawer. Otherwise they would wait there and come on
   air with the scene, long after they happened.
7. **An edit in the Preview stays off the Program.** In studio mode the
   Program draws the widget of the last Transition (ADR-0273). Each
   drawer therefore has settings of its own: they say which alerts it
   shows, whether with the viewer's message, and how they move. The
   queue, and so its pace (how long an alert stays, the gap, the rate),
   is one for all: a new pace applies on air at once.
8. **Without them a canvas says so.** A canvas made without the services
   (tests, another composition) keeps reporting the widget as not drawn,
   with the reason.

## Consequences

- A message or a test alert reaches both previews, the recording, the
  stream, the canvases beside the program and the virtual camera.
- Each running canvas draws its own copy of a widget. A chat widget is
  drawn again when the chat changes; an alert widget at every frame of
  the 300 ms an alert takes to come in and to go, and once in between.
  Sharing one drawing between canvases would save those renders and was
  left out: canvases have their own rates, and an idle widget costs one
  revision read per frame.
- What a viewer's message says is on air as soon as it is in the chat.
  The widget's filters and the platform's deletions apply to it; there
  is no hold for review.
- Outside Windows no canvas is composed yet, so only the previews draw
  the widgets there.

## Verification

- `cargo test -p openrecord-desktop -- widget`: a chat message and a test
  alert light a dark picture in the two previews and on the program's
  canvas (CPU), and on the virtual camera's (WARP), through the app's
  own wiring; the app's previews, program and camera hold the views'
  services; a canvas beside the program shares them; no chat is joined.
- Not verified: a real recording, stream or camera client, NVENC, and
  the look of the widgets on screen.
