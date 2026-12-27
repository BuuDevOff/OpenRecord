# ADR-0350: What an encoder refused is remembered, not the encoder, and four corrections of earlier decisions

- **Status:** Proposed
- **Date:** 2026-12-23
- **Authors:** BuuDevOff
- **Related:** `TASK.md` 2, 4, 5 and 7; ADR-0330 (an encoder gives way),
  ADR-0324 (the trial), ADR-0345 (a chosen card), ADR-0333 (videos heard
  in time), ADR-0295 (edits followed in place), ADR-0305 (alert widgets),
  ADR-0129 (identifiers are per collection), ADR-0164 and ADR-0296 (the
  formats of cameras).
- **Code:** `apps/desktop/src/recording/windows/encoder_retry.rs` and
  `prepared.rs`; `crates/capture/src/video_file/matroska.rs`;
  `crates/application/src/services/scene_sources/inputs/ending.rs`;
  `crates/application/src/services/alerts.rs` (`WidgetKey`);
  `crates/application/src/ports/video_devices.rs`
  (`VideoDeviceCatalog::known_modes`);
  `crates/ui/src/views/production/scenes/device_settings.rs`.
- **Supersedes / superseded by:** none. It changes one sentence each of
  ADR-0330 section 3, ADR-0333, ADR-0295 and ADR-0164 section 2, as said
  below.

## Context

Reviews of merged work left five limits that earlier decisions had
accepted, or had not seen:

- a graphics card's encoder that did not open once was left out until the
  application was started again, even when the canvas size or the setting
  it had refused was put back;
- the sound of a Matroska video with an AAC track was heard 21 to 23 ms
  late;
- a loop switched off within the last three pictures of a video let one
  more pass play, since those pictures were read already;
- alerts were queued by the number of their widget: with the preview and a
  recording both drawing, one of them still held the queue when the other
  followed a collection switch, and the alert went on in the widget that
  had the same number in the new collection;
- the Format menu read a camera's formats once, so a camera plugged in
  again on another port showed those of the first port.

## Decision

### 1. What was refused is remembered (changes ADR-0330 section 3)

The first encoder that did not open is kept, with what runs instead for
each thing it was asked: codec, size, frame rate, colour, rate control and
the rate a joining stream switches to, after the saved settings. A start
that asks a thing known goes straight to its answer. One that asks
something new gives that encoder one trial with exactly those settings,
then remembers how it went. So starts of Record and Go Live, or of two
canvases, in turn try nothing again.

- Nothing is tried while a pipeline runs: an output that joins it takes
  its encoder.
- 16 answers are kept; the oldest goes first.
- Another device or another chosen card forgets them all, as before.
- An encoder left out by the trial of the first start is tried again on
  the same rule: that trial asks a recording's own settings, not the
  user's.
- A bitrate chosen for one destination is not part of what is compared: a
  limit applied to a stream is not what a driver refuses to open for.

### 2. The samples an AAC encoder adds are taken off Matroska files (adds to ADR-0333)

`CodecDelay` of the first AAC track moves the sound earlier by as much,
like an MP4 edit list. It is read from the file's own headers, as Media
Foundation does not tell it. A delay above one second is not believed, and
other codecs are left as they were: their decoders already take a part of
it off, and not the same part after a seek.

### 3. A loop switched off ends with the pass shown (changes ADR-0295)

The helper that reads ahead tells at which playing times it started again.
When looping is switched off, the first of them still to come is the end:
the pictures and the sound of the passes after it are dropped, and the
helper leaves. Switched on again before that end, the video goes on from
where it is.

### 4. Alerts are queued by collection and widget (adds to ADR-0129)

`WidgetKey` is the widget's source number and the scene service's
`opened()`. An alert widget is opened again at a collection switch, as
what plays already was. The service keeps no "current collection" of its
own: the preview and a recording follow a switch at different moments, and
each says which collection it draws.

For the same reason the display picker closes at a switch, and a file
chosen in a dialog is dropped when another collection was opened
meanwhile.

### 5. The formats shown are those of the camera as it is (changes ADR-0164 section 2)

Reading formats activates the camera, which Windows may count as an
access, so the menu still never does it by itself for a camera whose
formats it knows. It has them from three other places:

- each time the menu opens, from the session that has the camera open, if
  there is one (`known_modes`): it reads them again after a replug, and
  asking it activates nothing;
- by reading again once a listing did not hold the camera;
- by reading again when the user asks, with a new entry at the end of the
  Format section. The menu stays open to show them.

## Options considered

- **Trying the refused encoder at every start.** Simpler, but a refused
  size would cost a trial, several hundred milliseconds with some drivers,
  at each start of each output.
- **Trying it when Settings are saved.** It would open an encoder session
  that nobody asked for, and a canvas can change in other ways.
- **Emptying the alert queues at a switch.** The service would have to
  know when every view has followed; a view still drawing the former
  collection would lose its alert first.
- **Reading a camera's formats each time the menu opens.** It turns the
  camera's light on for a look at a menu.
- **The date Windows last saw the device arrive.** It would tell a replug
  without activating anything, but needs a part of the Windows API that
  the capture crate does not include; it can replace the third case later.

## Consequences

- Putting a setting back is enough to have the card's encoder again; the
  first start after a new setting may take one trial longer, only on a
  computer whose encoder refused something before.
- The Output page and Record name the encoder in use as of the last start:
  the page still says that the card's encoder did not open until the next
  start tried it.
- `VideoDeviceCatalog` has one more method, with a default that knows
  nothing; no backend had to change.
- A camera plugged in again on another port between two openings of the
  menu, with no scene showing it, still shows its former formats until the
  user asks for them to be read. The capture itself always reads them when
  it opens.

## Evidence

- Desktop: `a_refused_size_put_back_has_the_encoder_tried_once` and
  `nothing_is_tried_while_a_pipeline_runs` (tries counted), and
  `the_program_is_on_its_encoder_again_once_the_canvas_it_refused_is_changed`
  (the app's program, Microsoft's encoder on WARP refusing a canvas 8192
  pixels wide); `an_alert_does_not_follow_the_previews_into_another_collection`
  (the app's own previews and a real switch).
- Capture: `the_samples_an_aac_encoder_adds_are_not_heard_in_matroska`, on
  flash and beep files made by FFmpeg: 0.3 ms at most from the start and
  after a seek, 23 ms before.
- Application: `a_loop_switched_off_in_the_last_pictures_ends_with_them`,
  `a_loop_switched_off_near_the_end_is_not_heard_again`,
  `an_alert_under_way_does_not_go_on_in_the_widget_of_another_collection`,
  `the_alerts_of_a_widget_stay_in_its_collection`.
- UI: `the_formats_of_a_camera_on_screen_are_its_own_at_each_opening`,
  `the_formats_are_read_again_when_the_user_asks_and_the_menu_stays`,
  `what_was_open_on_a_source_does_not_edit_another_collection`.

## Not verified

- Any encoder of a graphics card: what a driver refuses, and how long its
  trial takes, were not measured.
- A real camera unplugged and plugged in on another port.
- Matroska files with Opus, MP3, Vorbis or FLAC sound keep the delay they
  had: up to 36 ms for MP3 and 21 ms for FLAC, measured on files made by
  FFmpeg.
